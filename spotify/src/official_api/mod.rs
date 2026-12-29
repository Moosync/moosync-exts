pub mod auth;
mod mapper;
mod recommendations;

use futures::StreamExt;
use moosync_edk::{
    error, info,
    types::{Album, Artist, Playlist, SearchResult, Song},
};
use oauth2::PkceCodeVerifier;
use rspotify::{
    AuthCodePkceSpotify,
    clients::OAuthClient,
    model::{
        AlbumId, ArtistId, FullArtist, PlayableItem, PlaylistId,
        SearchResult as RspotifySearchResult, SearchType, SimplifiedArtist, SubscriptionLevel,
        TrackId,
    },
    prelude::BaseClient,
};
use url::Url;

use crate::errors::OfficialApiError;
use crate::pagination::Pagination;
use crate::recommendations::artist_name_matches;

pub(crate) use auth::SpotifyConfig;
pub use auth::TokenHolder;
use auth::OAuth2Client;
use oauth2::CsrfToken;

pub type OfficialApiResult<T> = Result<T, OfficialApiError>;

const SPOTIFY_PREFIX: &str = "app.moosync.spotify:";

#[derive(Debug, Default)]
pub(crate) struct ApiClient {
    pub(super) api_client: AuthCodePkceSpotify,
    pub(super) config: SpotifyConfig,
    pub(super) verifier: Option<(OAuth2Client, PkceCodeVerifier, CsrfToken)>,
    pub(super) tokens: Option<TokenHolder>,
    is_premium: bool,
}

fn is_spotify_prefixed(id: &str) -> bool {
    id.starts_with(SPOTIFY_PREFIX) || id.starts_with("spotify:")
}

impl ApiClient {
    pub fn new(config: SpotifyConfig) -> Self {
        Self {
            config,
            ..Default::default()
        }
    }

    pub async fn get_username(&mut self) -> OfficialApiResult<Option<String>> {
        info!("Fetching user details for spotify");
        let user = match self.api_client.current_user().await {
            Ok(user) => user,
            Err(err) => {
                error!("Failed to fetch current_user: {:?}", err);
                return Err(OfficialApiError(err.to_string()));
            }
        };
        info!("Got user {:?}", user);
        if user.product == Some(SubscriptionLevel::Premium) {
            self.is_premium = true;
        }
        Ok(user.display_name)
    }

    pub fn is_premium(&self) -> bool {
        self.is_premium
    }

    pub async fn fetch_user_playlists(
        &self,
        pagination: Pagination,
    ) -> OfficialApiResult<(Vec<Playlist>, Pagination)> {
        let playlists = self
            .api_client
            .current_user_playlists_manual(Some(pagination.limit), Some(pagination.offset))
            .await
            .map_err(|e| format!("Failed to fetch playlists: {e}"))?;

        let ret = playlists
            .items
            .into_iter()
            .map(mapper::parse_playlist)
            .collect();
        Ok((ret, pagination.next_page()))
    }

    pub async fn get_playlist_content(
        &self,
        playlist: Playlist,
        pagination: Pagination,
    ) -> OfficialApiResult<(Vec<Song>, Pagination)> {
        let playlist_id_str = playlist.playlist_id.ok_or("Playlist ID cannot be none")?;
        let playlist_id = playlist_id_str
            .strip_prefix(SPOTIFY_PREFIX)
            .unwrap_or(&playlist_id_str);

        let items = self
            .api_client
            .playlist_items_manual(
                PlaylistId::from_id_or_uri(playlist_id).map_err(|e| e.to_string())?,
                None,
                None,
                Some(pagination.limit),
                Some(pagination.offset),
            )
            .await
            .map_err(|e| format!("Failed to fetch playlist items: {e}"))?;

        let ret = items
            .items
            .into_iter()
            .filter(|item| !item.is_local)
            .filter_map(|item| match item.track {
                Some(PlayableItem::Track(track)) => Some(mapper::parse_track(track)),
                _ => None,
            })
            .collect();
        Ok((ret, pagination.next_page()))
    }

    pub async fn search_tracks(&self, term: String, limit: u32) -> OfficialApiResult<Vec<Song>> {
        let mut songs = Vec::new();
        if let Ok(RspotifySearchResult::Tracks(items)) = self
            .api_client
            .search(&term, SearchType::Track, None, None, Some(limit), Some(0))
            .await
        {
            for item in items.items {
                songs.push(mapper::parse_track(item));
            }
        }
        Ok(songs)
    }

    pub async fn search(&self, term: String) -> OfficialApiResult<SearchResult> {
        let mut ret = SearchResult::default();

        macro_rules! search_and_parse {
            ($type:expr, $variant:path, $parse_fn:expr, $result_vec:expr) => {
                if let Ok($variant(items)) = self
                    .api_client
                    .search(&term, $type, None, None, Some(50), Some(0))
                    .await
                {
                    for item in items.items {
                        $parse_fn(item, &mut $result_vec);
                    }
                }
            };
        }

        search_and_parse!(
            SearchType::Track,
            RspotifySearchResult::Tracks,
            |item, vec: &mut Vec<Song>| vec.push(mapper::parse_track(item)),
            ret.songs
        );
        search_and_parse!(
            SearchType::Playlist,
            RspotifySearchResult::Playlists,
            |item, vec: &mut Vec<Playlist>| vec.push(mapper::parse_playlist(item)),
            ret.playlists
        );
        search_and_parse!(
            SearchType::Artist,
            RspotifySearchResult::Artists,
            |item: FullArtist, vec: &mut Vec<Artist>| {
                vec.push(mapper::parse_artist(
                    SimplifiedArtist {
                        external_urls: item.external_urls,
                        href: Some(item.href),
                        id: Some(item.id),
                        name: item.name,
                    },
                    Some(item.images),
                ));
            },
            ret.artists
        );
        search_and_parse!(
            SearchType::Album,
            RspotifySearchResult::Albums,
            |item, vec: &mut Vec<Album>| vec.push(mapper::parse_album(item)),
            ret.albums
        );

        Ok(ret)
    }

    pub async fn song_from_url(&self, url: String) -> OfficialApiResult<Song> {
        let track_id_str = Url::parse(&url)
            .map(|parsed| {
                let path = parsed.path().to_string();
                if path.starts_with("track:") {
                    url.clone()
                } else {
                    path
                }
            })
            .unwrap_or_else(|_| url.clone());

        let track = self
            .api_client
            .track(
                TrackId::from_id_or_uri(&track_id_str).map_err(|e| e.to_string())?,
                None,
            )
            .await
            .map_err(|e| format!("Failed to fetch track from URL: {e}"))?;

        Ok(mapper::parse_track(track))
    }

    pub async fn song_from_id(&self, id: String) -> OfficialApiResult<Song> {
        let stripped_id = id
            .strip_prefix(SPOTIFY_PREFIX)
            .or_else(|| id.strip_prefix("spotify:track:"))
            .or_else(|| id.strip_prefix("spotify:"))
            .unwrap_or(&id);
        self.song_from_url(stripped_id.trim().to_string()).await
    }

    pub async fn album_from_id(&self, id: String) -> OfficialApiResult<Album> {
        let stripped = id
            .strip_prefix(SPOTIFY_PREFIX)
            .or_else(|| id.strip_prefix("spotify:album:"))
            .or_else(|| id.strip_prefix("spotify:"))
            .unwrap_or(&id)
            .trim();
        let album_id = AlbumId::from_id(stripped).map_err(|e| e.to_string())?;
        let album = self
            .api_client
            .album(album_id, None)
            .await
            .map_err(|e| format!("Failed to fetch album: {e}"))?;
        Ok(mapper::parse_album(mapper::simplify_full_album(album)))
    }

    pub async fn artist_from_id(&self, id: String) -> OfficialApiResult<Artist> {
        let stripped = id
            .strip_prefix(SPOTIFY_PREFIX)
            .or_else(|| id.strip_prefix("spotify:artist:"))
            .or_else(|| id.strip_prefix("spotify:"))
            .unwrap_or(&id)
            .trim();
        let artist_id = ArtistId::from_id(stripped).map_err(|e| e.to_string())?;
        let artist = self
            .api_client
            .artist(artist_id)
            .await
            .map_err(|e| format!("Failed to fetch artist: {e}"))?;
        Ok(mapper::parse_full_artist(artist))
    }

    pub async fn playlist_from_id(&self, id: String) -> OfficialApiResult<Playlist> {
        let stripped = id
            .strip_prefix(SPOTIFY_PREFIX)
            .or_else(|| id.strip_prefix("spotify:playlist:"))
            .or_else(|| id.strip_prefix("spotify:"))
            .unwrap_or(&id)
            .trim();
        let playlist_id = PlaylistId::from_id(stripped).map_err(|e| e.to_string())?;
        let playlist = self
            .api_client
            .playlist(playlist_id, None, None)
            .await
            .map_err(|e| format!("Failed to fetch playlist: {e}"))?;
        Ok(mapper::parse_full_playlist(playlist))
    }

    async fn resolve_entity_id(
        &self,
        raw_id: Option<String>,
        fallback_name: Option<String>,
        pick_id: impl FnOnce(SearchResult) -> Option<String>,
    ) -> OfficialApiResult<Option<String>> {
        if let Some(id) = raw_id.filter(|id| !id.trim().is_empty())
            && is_spotify_prefixed(&id)
        {
            return Ok(Some(id));
        }
        if let Some(name) = fallback_name.filter(|name| !name.trim().is_empty()) {
            let res = self.search(name).await?;
            return Ok(pick_id(res));
        }
        Ok(None)
    }

    pub async fn get_album_content(
        &self,
        album: Album,
        pagination: Pagination,
    ) -> OfficialApiResult<(Vec<Song>, Pagination)> {
        let raw_id = self
            .resolve_entity_id(album.album_id, album.album_name, |res| {
                res.albums.into_iter().next().and_then(|a| a.album_id)
            })
            .await?;
        let id = raw_id.ok_or("Could not find album ID")?;
        let stripped = id.replace(SPOTIFY_PREFIX, "");
        let album_id = AlbumId::from_id_or_uri(&stripped).map_err(|e| e.to_string())?;

        let full_album = self
            .api_client
            .album(album_id.clone(), None)
            .await
            .map_err(|e| format!("Failed to fetch album: {e}"))?;
        let album_tracks = self
            .api_client
            .album_track_manual(
                album_id,
                None,
                Some(pagination.limit),
                Some(pagination.offset),
            )
            .await
            .map_err(|e| format!("Failed to fetch album tracks: {e}"))?;

        let simplified_album = mapper::simplify_full_album(full_album);
        let songs = album_tracks
            .items
            .into_iter()
            .map(|track| {
                let mut full_track = mapper::get_full_track_from_simplified(track);
                full_track.album = simplified_album.clone();
                mapper::parse_track(full_track)
            })
            .collect();
        Ok((songs, pagination.next_page()))
    }

    pub async fn get_artist_content(
        &self,
        artist: Artist,
        pagination: Pagination,
    ) -> OfficialApiResult<(Vec<Song>, Pagination)> {
        if pagination.token.is_some() {
            return Ok((vec![], pagination.next_page_wtoken(None)));
        }

        let target_name = artist.artist_name.clone();
        let raw_id = self
            .resolve_entity_id(artist.artist_id, artist.artist_name, |res| {
                let target = target_name.as_deref()?;
                res.artists
                    .into_iter()
                    .find(|a| {
                        a.artist_name
                            .as_deref()
                            .is_some_and(|candidate| artist_name_matches(candidate, target))
                    })
                    .and_then(|a| a.artist_id)
            })
            .await?;
        let id = raw_id.ok_or("Could not find artist ID")?;
        let stripped = id.strip_prefix(SPOTIFY_PREFIX).unwrap_or(&id);
        let artist_id = ArtistId::from_id_or_uri(stripped).map_err(|e| e.to_string())?;

        let mut songs = Vec::new();
        let mut next_page_tokens = Vec::new();
        let mut albums_stream = self.api_client.artist_albums(artist_id.clone(), [], None);
        let mut album_ids = Vec::new();

        while let Some(album_res) = albums_stream.next().await {
            let album = album_res.map_err(|e| format!("Failed to fetch artist albums: {e}"))?;
            if let Some(id) = album.id {
                album_ids.push(id);
            }
        }

        for chunk in album_ids.chunks(20) {
            if let Ok(albums) = self.api_client.albums(chunk.to_vec(), None).await {
                for album in albums {
                    let simplified_album = mapper::simplify_full_album(album.clone());
                    let parsed = album
                        .tracks
                        .items
                        .into_iter()
                        .filter(|track| {
                            track
                                .artists
                                .iter()
                                .any(|track_artist| track_artist.id.as_ref() == Some(&artist_id))
                        })
                        .map(|track| {
                            let mut full_track = mapper::get_full_track_from_simplified(track);
                            full_track.album = simplified_album.clone();
                            mapper::parse_track(full_track)
                        });
                    songs.extend(parsed);
                    if let Some(next) = album.tracks.next {
                        next_page_tokens.push(next);
                    }
                }
            }
        }

        let next_page_token = next_page_tokens.join(";");
        Ok((songs, pagination.next_page_wtoken(Some(next_page_token))))
    }
}
