//! Last.fm Moosync extension entrypoint for scrobbling and recommendations.

use std::collections::HashSet;
use std::sync::Mutex;

use cache_keys::{RECOMMENDATIONS_EXPLORE_TTL_SECS, RECOMMENDATIONS_HISTORY_TTL_SECS};
use client::Client;
use moosync_edk::{
    MoosyncResult,
    api::{self, Accounts, PlayerEvents, Provider},
    cache::{get_cache, set_cache_with_ttl},
    error,
    handler::register_extension,
    info,
    types::{
        ExtensionAccountDetail, GetCurrentSongRequest, OauthCallbackRequest,
        OauthCallbackResponse, PerformAccountLoginRequest, PerformAccountLoginResponse,
        RecommendationContext, RegisterOauthRequest, RequestedRecommendationsRequest,
        RequestedRecommendationsResponse, ScrobbleRequest, SetAccountRequest, Song,
        SongChangedRequest,
    },
    warn,
};
use recommendations::{
    RecommendationCollector, RecommendationOptions, build_analytics_seeds, history_fingerprint,
    interleave_groups, interleave_lists, resolve_recommendation_limit, sample_diverse_seeds,
    seed_artist_and_title,
};

mod cache_keys;
mod client;
mod recommendations;

const MAX_TRACK_SEEDS: usize = 4;
const MAX_ARTIST_SEEDS: usize = 2;
const SIMILAR_TRACKS_PER_SEED: usize = 12;
const SIMILAR_ARTISTS_PER_SEED: usize = 3;
const TOP_TRACKS_PER_SIMILAR_ARTIST: usize = 5;
const USER_TOP_TRACKS_LIMIT: usize = 15;

struct LastFMExtension {
    client: Mutex<Client>,
}

impl LastFMExtension {
    pub fn new() -> Self {
        Self {
            client: Mutex::new(Client::new(
                "85ac9a982f718673f1cdbb9d8d6fba19",
                "f075c733fe5c8bb55fbb338f2ac739b0",
            )),
        }
    }

    fn sync_account(&self) {
        let username = self.client.lock().unwrap().get_username();
        let _ = api::set_account(SetAccountRequest {
            account: Some(ExtensionAccountDetail {
                id: "lastfm".into(),
                package_name: "lastfm".into(),
                name: "Last.fm".into(),
                bg_color: "red".into(),
                icon: "".into(),
                logged_in: username.is_some(),
                username,
            }),
        });
    }

    fn fetch_session(&self) -> MoosyncResult<()> {
        match api::get_secure::<client::Session>("session") {
            Ok(Some(parsed_session)) => {
                self.client.lock().unwrap().set_session(parsed_session);
                self.sync_account();
            }
            Ok(None) => warn!("Session could not be retrieved"),
            Err(err) => error!("Failed to parse existing session: {err}"),
        }

        Ok(())
    }

    /// Expands seed artists via `artist.getSimilar` and interleaved `artist.getTopTracks`.
    fn collect_similar_artist_tracks(client: &Client, seed_artists: Vec<String>) -> Vec<Song> {
        let mut artist_groups = Vec::new();
        let mut seen_similar_artists = HashSet::new();
        for seed_artist in seed_artists.into_iter().take(MAX_ARTIST_SEEDS) {
            let similar_artists =
                match client.get_similar_artists(&seed_artist, SIMILAR_ARTISTS_PER_SEED) {
                    Ok(list) => list,
                    Err(err) => {
                        warn!("Last.fm artist.getSimilar failed for {seed_artist}: {err}");
                        continue;
                    }
                };
            for similar_artist in similar_artists {
                if !seen_similar_artists.insert(similar_artist.to_lowercase()) {
                    continue;
                }
                match client.get_artist_top_tracks(&similar_artist, TOP_TRACKS_PER_SIMILAR_ARTIST) {
                    Ok(top) if !top.is_empty() => artist_groups.push(top),
                    Ok(_) => {}
                    Err(err) => {
                        warn!("Last.fm artist.getTopTracks failed for {similar_artist}: {err}");
                    }
                }
            }
        }
        interleave_groups(artist_groups)
    }

    /// Collects interleaved similar tracks and similar-artist top tracks for diverse seed songs.
    fn collect_seed_recommendations(
        client: &Client,
        seed_source: &[Song],
        opts: &RecommendationOptions<'_>,
    ) -> Vec<Song> {
        let sampled = sample_diverse_seeds(seed_source, MAX_TRACK_SEEDS);
        let mut track_groups = Vec::new();
        let mut seed_artists = Vec::new();
        let mut seen_seed_artists = HashSet::new();

        for seed in &sampled {
            let (artist_opt, title_opt) = seed_artist_and_title(seed);
            let Some(artist) = artist_opt else {
                continue;
            };
            let artist_key = artist.to_lowercase();
            if seen_seed_artists.insert(artist_key) {
                seed_artists.push(artist.clone());
            }
            if let Some(title) = title_opt {
                match client.get_similar_tracks(&artist, &title, SIMILAR_TRACKS_PER_SEED) {
                    Ok(similar) if !similar.is_empty() => track_groups.push(similar),
                    Ok(_) => {}
                    Err(err) => {
                        warn!("Last.fm track.getSimilar failed for {artist} - {title}: {err}");
                    }
                }
            }
        }

        let mut tracks = interleave_groups(track_groups);
        let usable_count = RecommendationCollector::count_usable(&tracks, seed_source, opts);
        if usable_count < opts.limit {
            tracks.extend(Self::collect_similar_artist_tracks(client, seed_artists));
        }

        tracks
    }
}

moosync_edk::impl_default_traits!(
    LastFMExtension: PlayerProvider, DatabaseEvents, PreferenceEvents, ContextMenu
);

impl PlayerEvents for LastFMExtension {
    fn song_changed(&self, _: SongChangedRequest) -> MoosyncResult<()> {
        let client = self.client.lock().unwrap();
        if let Ok(resp) = api::get_current_song(GetCurrentSongRequest {})
            && let Some(current_song) = resp.song
        {
            client.set_now_playing(current_song);
        }

        Ok(())
    }
}

impl Provider for LastFMExtension {
    fn scrobble(&self, req: ScrobbleRequest) -> MoosyncResult<()> {
        let client = self.client.lock().unwrap();
        if let Some(song) = req.song {
            client.scrobble(song);
        }
        Ok(())
    }

    /// Generates Last.fm recommendations from track/artist similarity and optional user top tracks.
    fn requested_recommendations(
        &self,
        req: RequestedRecommendationsRequest,
    ) -> MoosyncResult<RequestedRecommendationsResponse> {
        let username = self.client.lock().unwrap().get_username();
        let logged_in = username.is_some();
        let has_related = !req.related_songs.is_empty();
        let is_autoplay = req.context == Some(RecommendationContext::Autoplay as i32);
        let limit = resolve_recommendation_limit(req.limit);
        let opts = RecommendationOptions {
            exclude_song_ids: &req.exclude_song_ids,
            exclude_titles_artists: &req.exclude_titles_artists,
            limit,
        };
        let (cache_key, ttl_secs) = if has_related {
            (
                cache_keys::recommendations_history(
                    logged_in,
                    &history_fingerprint(&req.related_songs),
                ),
                RECOMMENDATIONS_HISTORY_TTL_SECS,
            )
        } else {
            (
                cache_keys::recommendations_explore(logged_in),
                RECOMMENDATIONS_EXPLORE_TTL_SECS,
            )
        };

        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedRecommendationsResponse>(&cache_key)
        {
            let filtered =
                RecommendationCollector::filter_cached(cached.songs, &req.related_songs, &opts);
            if !filtered.is_empty() {
                return Ok(RequestedRecommendationsResponse { songs: filtered });
            }
        }

        let analytics_seeds = if has_related {
            Vec::new()
        } else {
            build_analytics_seeds()
        };
        let seed_source: &[Song] = if has_related {
            &req.related_songs
        } else {
            &analytics_seeds
        };

        let (history_tracks, user_tracks) = {
            let client = self.client.lock().unwrap();
            let history_tracks = Self::collect_seed_recommendations(&client, seed_source, &opts);
            let user_tracks = if let Some(ref user) = username {
                match client.get_user_top_tracks(user, USER_TOP_TRACKS_LIMIT) {
                    Ok(tracks) => tracks,
                    Err(err) => {
                        warn!("Last.fm user.getTopTracks failed for {user}: {err}");
                        Vec::new()
                    }
                }
            } else {
                Vec::new()
            };
            (history_tracks, user_tracks)
        };

        let blended = if user_tracks.is_empty() {
            history_tracks
        } else if is_autoplay || has_related {
            interleave_lists(history_tracks, user_tracks)
        } else {
            interleave_lists(user_tracks, history_tracks)
        };

        let mut collector = RecommendationCollector::from_request(seed_source, &opts);
        collector.extend_unique(blended);
        let songs = collector.into_songs();
        let response = RequestedRecommendationsResponse { songs };
        if !response.songs.is_empty() {
            let _ = set_cache_with_ttl(&cache_key, &response, Some(ttl_secs));
        }
        Ok(response)
    }
}

impl Accounts for LastFMExtension {
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        info!("Performing account login {}", args.login_status);
        if args.login_status {
            let res = self.client.lock().unwrap().login();
            return Ok(PerformAccountLoginResponse {
                url: res,
                device_code: None,
                extra_content: None,
                webview: None,
            });
        }

        self.client.lock().unwrap().logout();
        api::delete_secure("session")?;
        self.sync_account();
        Ok(PerformAccountLoginResponse {
            url: String::new(),
            device_code: None,
            extra_content: None,
            webview: None,
        })
    }

    fn oauth_callback(&self, req: OauthCallbackRequest) -> MoosyncResult<OauthCallbackResponse> {
        info!("Got oauth callback {:?}", req);
        {
            let mut client = self.client.lock().unwrap();
            match client.authorize(req.callback_uri) {
                Ok(s) => {
                    if let Err(e) = api::set_secure("session", &s) {
                        error!("Failed to set lastfm token in secure store {}", e);
                    }
                }
                Err(e) => {
                    error!("Error while authorizing: {}", e);
                    return Err(e);
                }
            }
        }

        self.sync_account();
        Ok(OauthCallbackResponse {
            extra_content: None,
        })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing LastFMExtension");

    let extension = LastFMExtension::new();
    extension.fetch_session().unwrap();
    extension.sync_account();

    register_extension(Box::new(extension)).unwrap();

    for route in ["lastfmcallback", "lastfm"] {
        if let Err(e) = api::register_oauth(RegisterOauthRequest {
            url: route.to_string(),
        }) {
            error!("Failed to register oauth callback {:?}: {:?}", route, e);
        }
    }

    info!("Initialized LastFMExtension");
}

fn main() {}
