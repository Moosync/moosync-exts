use std::sync::Mutex;

use moosync_edk::{
    api::{
        self, get_cache, set_cache, set_cache_with_ttl, Accounts, ContextMenu, DatabaseEvents,
        Extension, PlayerEvents, PlayerProvider, PreferenceEvents, Provider,
    },
    cache::INFINITE_CACHE_TTL,
    error,
    handler::register_extension,
    info,
    types::{
        CustomRequest, CustomRequestResponse, PerformAccountLoginRequest,
        PerformAccountLoginResponse, PlaybackDetailsRequestedRequest,
        PlaybackDetailsRequestedResponse, PreferenceItem, PreferenceType,
        RegisterUserPreferenceRequest, RequestedAlbumSongsRequest, RequestedAlbumSongsResponse,
        RequestedArtistSongsRequest, RequestedArtistSongsResponse, RequestedPlaylistSongsRequest,
        RequestedPlaylistSongsResponse, RequestedPlaylistsRequest, RequestedPlaylistsResponse,
        RequestedSearchResultRequest, RequestedSearchResultResponse,
    },
    MoosyncResult,
};

mod cache_keys;
mod error;
mod koel;
mod pagination;
mod url_parser;
mod utils;

pub struct KoelExtension {
    pub inner: Mutex<koel::KoelClient>,
}

impl Default for KoelExtension {
    fn default() -> Self {
        Self::new()
    }
}

impl KoelExtension {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(koel::KoelClient::new()),
        }
    }
}

impl PlayerEvents for KoelExtension {}
impl PlayerProvider for KoelExtension {}
impl Provider for KoelExtension {
    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let query = req.query.trim();
        if query.is_empty() {
            return Ok(RequestedSearchResultResponse::default());
        }

        let mut inner = self.inner.lock().unwrap();
        let query_kind = url_parser::classify_query(query, inner.koel_url());
        if matches!(
            query_kind,
            url_parser::KoelQuery::ForeignUrl | url_parser::KoelQuery::UnsupportedKoelUrl
        ) {
            return Ok(RequestedSearchResultResponse::default());
        }

        let cache_key = cache_keys::search(query);
        if let Ok(Some(cached)) = get_cache::<RequestedSearchResultResponse>(&cache_key) {
            return Ok(cached);
        }

        let resp = match query_kind {
            url_parser::KoelQuery::Song(id) => RequestedSearchResultResponse {
                songs: inner.get_song_by_id(&id)?.into_iter().collect(),
                ..Default::default()
            },
            url_parser::KoelQuery::Album(id) => RequestedSearchResultResponse {
                albums: inner.get_album_by_id(&id)?.into_iter().collect(),
                ..Default::default()
            },
            url_parser::KoelQuery::Artist(id) => RequestedSearchResultResponse {
                artists: inner.get_artist_by_id(&id)?.into_iter().collect(),
                ..Default::default()
            },
            url_parser::KoelQuery::Playlist(id) => RequestedSearchResultResponse {
                playlists: inner.get_playlist_by_id(&id)?.into_iter().collect(),
                ..Default::default()
            },
            _ => {
                let res = inner.search(query.to_string())?;
                RequestedSearchResultResponse {
                    songs: res.songs,
                    playlists: res.playlists,
                    artists: res.artists,
                    albums: res.albums,
                }
            }
        };
        if !resp.songs.is_empty()
            || !resp.albums.is_empty()
            || !resp.artists.is_empty()
            || !resp.playlists.is_empty()
        {
            let _ = set_cache_with_ttl(&cache_key, &resp, Some(7200));
        }
        Ok(resp)
    }

    fn requested_playlists(
        &self,
        _: RequestedPlaylistsRequest,
    ) -> MoosyncResult<RequestedPlaylistsResponse> {
        let mut inner = self.inner.lock().unwrap();
        if !inner.is_logged_in() {
            return Err("Not logged in".into());
        }

        let cache_key = cache_keys::user_playlists();
        if let Ok(Some(cached)) = get_cache::<RequestedPlaylistsResponse>(&cache_key) {
            return Ok(cached);
        }

        let playlists = inner.get_playlists()?;
        let resp = RequestedPlaylistsResponse { playlists };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(3600));
        Ok(resp)
    }

    fn requested_playlist_songs(
        &self,
        req: RequestedPlaylistSongsRequest,
    ) -> MoosyncResult<RequestedPlaylistSongsResponse> {
        let id = req.id.replace("app.moosync.koel:", "");
        let cache_key = cache_keys::playlist_songs(&id, req.page_token.as_deref());
        if !req.refresh
            && let Ok(Some(cached)) = get_cache::<RequestedPlaylistSongsResponse>(&cache_key)
        {
            return Ok(cached);
        }

        let mut inner = self.inner.lock().unwrap();
        let res = inner.get_playlist_content(&id, req.page_token, req.refresh)?;
        let resp = RequestedPlaylistSongsResponse {
            songs: res.songs,
            next_page_token: res.next_page_token,
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(3600));
        Ok(resp)
    }

    fn requested_artist_songs(
        &self,
        req: RequestedArtistSongsRequest,
    ) -> MoosyncResult<RequestedArtistSongsResponse> {
        let artist = req.artist.ok_or("No artist provided")?;
        let artist_id = artist
            .artist_id
            .as_deref()
            .map(|id| id.strip_prefix("app.moosync.koel:").unwrap_or(id).trim())
            .filter(|id| !id.is_empty());
        let cache_id = artist_id
            .or(artist.artist_name.as_deref())
            .ok_or("Artist not found")?;
        let cache_key = cache_keys::artist_songs(cache_id, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedArtistSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let mut inner = self.inner.lock().unwrap();
        let res = if let Some(id) = artist_id {
            inner.get_songs_by_artist_id(id, req.page_token)?
        } else {
            let artist_name = artist.artist_name.ok_or("Artist not found")?;
            inner.get_songs_by_artist_name(&artist_name, req.page_token)?
        };
        let resp = RequestedArtistSongsResponse {
            songs: res.songs,
            next_page_token: res.next_page_token,
        };
        let _ = set_cache_with_ttl(&cache_key, &resp, Some(86400));
        Ok(resp)
    }

    fn requested_album_songs(
        &self,
        req: RequestedAlbumSongsRequest,
    ) -> MoosyncResult<RequestedAlbumSongsResponse> {
        let album = req.album.ok_or("No album provided")?;
        let album_id = album
            .album_id
            .as_deref()
            .map(|id| id.strip_prefix("app.moosync.koel:").unwrap_or(id).trim())
            .filter(|id| !id.is_empty());
        let cache_id = album_id
            .or(album.album_name.as_deref())
            .ok_or("Album not found")?;
        let cache_key = cache_keys::album_songs(cache_id, req.page_token.as_deref());
        if let Ok(Some(cached)) = get_cache::<RequestedAlbumSongsResponse>(&cache_key) {
            return Ok(cached);
        }

        let mut inner = self.inner.lock().unwrap();
        let res = if let Some(id) = album_id {
            inner.get_songs_by_album_id(id, req.page_token)?
        } else {
            let album_name = album.album_name.ok_or("Album not found")?;
            inner.get_songs_by_album_name(&album_name, req.page_token)?
        };
        let resp = RequestedAlbumSongsResponse {
            songs: res.songs,
            next_page_token: res.next_page_token,
        };
        let _ = set_cache(&cache_key, &resp);
        Ok(resp)
    }

    fn playback_details_requested(
        &self,
        req: PlaybackDetailsRequestedRequest,
    ) -> MoosyncResult<PlaybackDetailsRequestedResponse> {
        let song = req.song.ok_or("No song provided")?;
        let inner = song.song.ok_or("No inner song provided")?;
        let is_koel_ext = matches!(
            inner.extension.as_deref(),
            Some("app.moosync.koel") | Some("koel")
        );
        let id_or_url = inner
            .playback_url
            .map(|p| p.url)
            .or(inner.id)
            .ok_or("No song id or playback_url")?;
        let is_koel_url = id_or_url.starts_with("extension://app.moosync.koel/")
            || id_or_url.starts_with("app.moosync.koel:");
        if !is_koel_ext && !is_koel_url {
            return Err("Not a Koel song".into());
        }
        let cleaned = id_or_url.replace("app.moosync.koel:", "");
        let track_id = cleaned.replace("extension://app.moosync.koel/", "");
        let offline_key = cache_keys::playback_offline(&track_id);
        let online = koel::is_online();

        let resolved = self.inner.lock().unwrap().handle_custom_request(cleaned);
        match resolved {
            Ok(stream_url) => {
                let resp = PlaybackDetailsRequestedResponse {
                    url: stream_url,
                    duration: inner.duration,
                    decryption_key: None,
                    cache_key: Some(format!("koel:{track_id}")),
                    expires_at: None,
                };
                if let Err(err) =
                    set_cache_with_ttl(&offline_key, &resp, Some(INFINITE_CACHE_TTL))
                {
                    error!(
                        "Failed to save offline playback cache for {}: {:?}",
                        track_id, err
                    );
                }
                Ok(resp)
            }
            Err(err) => {
                if let Ok(Some(cached)) =
                    get_cache::<PlaybackDetailsRequestedResponse>(&offline_key)
                    && !cached.url.is_empty()
                {
                    return Ok(cached);
                }
                if !online {
                    return Err("Offline and no cached Koel playback details found".into());
                }
                Err(err.into())
            }
        }
    }

    fn custom_request(&self, req: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        let inner = self.inner.lock().unwrap();
        let url = req
            .payload
            .and_then(|payload| {
                moosync_edk::api::from_proto_struct::<moosync_edk::serde_json::Value>(payload)
                    .ok()?
                    .get("url")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or(req.request_id);
        if url.is_empty() {
            return Err("No url or request_id provided".into());
        }
        Ok(CustomRequestResponse {
            mime_type: None,
            data: None,
            redirect_url: Some(inner.handle_custom_request(url)?),
        })
    }
}
impl DatabaseEvents for KoelExtension {}
impl PreferenceEvents for KoelExtension {}
impl ContextMenu for KoelExtension {}
impl Accounts for KoelExtension {
    fn perform_account_login(
        &self,
        args: PerformAccountLoginRequest,
    ) -> MoosyncResult<PerformAccountLoginResponse> {
        let mut inner = self.inner.lock().unwrap();
        let resp = inner.perform_account_login(args.login_status);
        info!("Got resp {:?}", resp);
        Ok(PerformAccountLoginResponse {
            url: resp?,
            device_code: None,
            extra_content: None,
            ..Default::default()
        })
    }
}
impl Extension for KoelExtension {}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing KoelExtension");
    let extension = KoelExtension::new();
    let _ = extension.inner.lock().unwrap().sync_account();
    register_extension(Box::new(extension)).unwrap();

    let _ = api::register_user_preference(RegisterUserPreferenceRequest {
        prefs: vec![
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Instance URL".into(),
                id: "koel_instance_url".into(),
                subtitle: "Full URL to your koel instance".into(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Email".into(),
                id: "koel_username".into(),
                subtitle: "Email for your koel account".into(),
                ..Default::default()
            },
            PreferenceItem {
                pref_type: PreferenceType::TextInputGroup as i32,
                title: "Password".into(),
                id: "koel_password".into(),
                subtitle: "Password for your koel account".into(),
                ..Default::default()
            },
        ],
    });
    info!("Initialized KoelExtension");
}

fn main() {}
