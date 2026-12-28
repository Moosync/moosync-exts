use futures::executor::block_on;
use http::header::{ACCEPT, AUTHORIZATION, HeaderName, HeaderValue};
use jellyfin_openapi::{
    apis::{
        artist_api::{self, GetArtistsParams},
        authentication_api::{
            self, AuthenticateUserByNameParams, AuthenticateWithQuickConnectParams,
            GetQuickConnectStateParams,
        },
        configuration::Configuration,
        instant_mix_api::{self, GetInstantMixFromItemParams},
        library_api::{self, GetItemParams, GetItemsParams, GetSimilarItemsParams},
        lyric_api::{self, GetLyricsParams},
        playlist_api::{self, GetPlaylistItemsParams},
        session_api::{
            self, ReportPlaybackProgressParams, ReportPlaybackStartParams,
            ReportPlaybackStoppedParams,
        },
        system_api,
        user_api::{self, GetUsersParams},
        user_data_api::{
            self, MarkFavoriteItemParams, MarkPlayedItemParams, UnmarkFavoriteItemParams,
        },
        user_view_api::{self, GetUserViewsParams},
        Error as OpenApiError,
    },
    models::{
        AuthenticateUserByName, BaseItemDto, BaseItemKind, CollectionType, ItemFields, ItemFilter,
        ItemSortBy, MediaStreamType, MediaType, PlayMethod, PlaybackProgressInfo,
        PlaybackStartInfo, PlaybackStopInfo, PublicSystemInfo, QuickConnectDto, SortOrder,
    },
};
use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::parse_lrc,
    http::{HttpRequest, request as http_request},
    types::{Album, Artist, Lyrics, Playlist, SearchResult, Song},
};
use reqwest::{Request, Response};
use reqwest_middleware::{Error as MiddlewareError, Middleware, Next, Result as MiddlewareResult};
use serde::{Deserialize, Serialize};

use crate::emby::{collapse_emby_query_params, rewrite_emby_path};
use crate::mapper::{
    AudioQuality, VIRTUAL_ALL_SONGS, VIRTUAL_FAVORITES, VIRTUAL_MOST_PLAYED,
    VIRTUAL_RECENTLY_ADDED, build_auth_header, build_quick_connect_url, build_remote_url,
    build_stream_url, map_album, map_artist, map_lyrics, map_playlist, map_song,
    normalize_server_url, opt_slice, opt_str, opt_string, pick_item_cover_urls, strip_item_id,
    virtual_playlists,
};

pub const DEFAULT_DEVICE_ID: &str = "moosync-jellyfin-1";
pub const DEFAULT_PAGE_LIMIT: u64 = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedSession {
    pub server_url: String,
    pub access_token: String,
    pub user_id: String,
    pub username: String,
    pub server_id: Option<String>,
    pub server_name: Option<String>,
    pub server_version: Option<String>,
    #[serde(default)]
    pub is_emby: bool,
    pub device_id: String,
    pub auth_mode: String,
}

#[derive(Debug, Clone)]
pub struct PendingQuickConnect {
    pub secret: String,
    pub server_url: String,
    pub server_info: PublicSystemInfo,
}

struct AuthMiddleware {
    user_id: Option<String>,
    token: Option<String>,
    auth_header: String,
    is_emby: bool,
}

#[cfg_attr(target_arch = "wasm32", async_trait::async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait::async_trait)]
impl Middleware for AuthMiddleware {
    async fn handle(
        &self,
        mut req: Request,
        extensions: &mut http::Extensions,
        next: Next<'_>,
    ) -> MiddlewareResult<Response> {
        let headers = req.headers_mut();
        if !headers.contains_key(ACCEPT) {
            headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        }
        if let Ok(value) = HeaderValue::from_str(&self.auth_header) {
            headers.insert(AUTHORIZATION, value);
        }
        if let Some(tok) = self.token.as_deref().filter(|t| !t.is_empty()) {
            if let Ok(value) = HeaderValue::from_str(tok) {
                headers.insert(HeaderName::from_static("x-emby-token"), value);
            }
        }
        if self.is_emby
            && let Some(uid) = self.user_id.as_deref().filter(|u| !u.is_empty())
        {
            let url = req.url_mut();
            if let Some(rewritten) = rewrite_emby_path(url.path(), uid) {
                url.set_path(&rewritten);
            }
            collapse_emby_query_params(url);
        }
        next.run(req, extensions).await.map_err(MiddlewareError::from)
    }
}

pub fn api_err<T>(err: OpenApiError<T>) -> MoosyncError {
    match err {
        OpenApiError::ResponseError(rc) => {
            MoosyncError::String(format!("Server returned HTTP {}: {}", rc.status.as_u16(), rc.content))
        }
        other => MoosyncError::String(other.to_string()),
    }
}

pub fn is_api_404<T>(err: &OpenApiError<T>) -> bool {
    matches!(err, OpenApiError::ResponseError(rc) if rc.status.as_u16() == 404)
}

fn item_fields() -> Vec<ItemFields> {
    vec![
        ItemFields::PrimaryImageAspectRatio,
        ItemFields::MediaSources,
        ItemFields::Genres,
        ItemFields::Overview,
        ItemFields::ChildCount,
        ItemFields::DateCreated,
    ]
}

fn playlist_fields() -> Vec<ItemFields> {
    vec![ItemFields::ChildCount, ItemFields::Overview, ItemFields::PrimaryImageAspectRatio]
}

fn artist_fields() -> Vec<ItemFields> {
    vec![ItemFields::PrimaryImageAspectRatio]
}

fn total_count(total: Option<i32>) -> u64 {
    total.and_then(|c| u64::try_from(c).ok()).unwrap_or(0)
}

pub fn is_emby_product(info: &PublicSystemInfo) -> bool {
    opt_str(&info.product_name).is_some_and(|n| n.to_ascii_lowercase().contains("emby"))
}

pub struct JellyfinClient {
    pub session: Option<SavedSession>,
    pub pending_qc: Option<PendingQuickConnect>,
    pub libraries: Vec<(String, String)>,
    pub is_emby: bool,
}

impl JellyfinClient {
    pub fn new(session: Option<SavedSession>) -> Self {
        let is_emby = session.as_ref().is_some_and(|s| s.is_emby);
        Self { session, pending_qc: None, libraries: Vec::new(), is_emby }
    }

    pub fn require_session(&self) -> MoosyncResult<&SavedSession> {
        self.session.as_ref().ok_or_else(|| "Not logged in to Jellyfin/Emby".into())
    }

    pub fn config_for(&self, base_url: &str, token: Option<&str>, device_id: &str, user_id: Option<&str>) -> Configuration {
        let auth_header = build_auth_header(device_id, token);
        let tok = token.filter(|t| !t.is_empty()).map(str::to_string);
        let client = reqwest_middleware::ClientBuilder::new(reqwest::Client::new())
            .with(AuthMiddleware {
                user_id: user_id.map(str::to_string),
                token: tok,
                auth_header,
                is_emby: self.is_emby,
            })
            .build();
        Configuration {
            base_path: base_url.trim_end_matches('/').to_string(),
            user_agent: None,
            client,
            ..Default::default()
        }
    }

    pub fn session_config(&self, session: &SavedSession) -> Configuration {
        self.config_for(&session.server_url, Some(&session.access_token), &session.device_id, Some(&session.user_id))
    }

    pub fn get_public_info(&self, base_url: &str) -> MoosyncResult<PublicSystemInfo> {
        let normalized = normalize_server_url(base_url)?;
        let cfg = self.config_for(&normalized, None, DEFAULT_DEVICE_ID, None);
        block_on(system_api::get_public_system_info(&cfg)).map_err(api_err)
    }

    pub fn login_password(&mut self, base_url: &str, info: &PublicSystemInfo, username: &str, password: &str) -> MoosyncResult<SavedSession> {
        let normalized = normalize_server_url(base_url)?;
        let cfg = self.config_for(&normalized, None, DEFAULT_DEVICE_ID, None);
        let auth = block_on(authentication_api::authenticate_user_by_name(
            &cfg,
            AuthenticateUserByNameParams {
                authenticate_user_by_name: AuthenticateUserByName {
                    username: Some(Some(username.to_string())),
                    pw: Some(Some(password.to_string())),
                },
            },
        ))
        .map_err(api_err)?;
        let token = opt_string(&auth.access_token).filter(|t| !t.is_empty()).ok_or("Missing access token")?;
        let user = auth.user.flatten().ok_or("Missing user object")?;
        let user_id = user.id.filter(|id| !id.is_empty()).ok_or("Missing user id")?;
        let session = SavedSession {
            server_url: normalized,
            access_token: token,
            user_id,
            username: opt_string(&user.name).unwrap_or_else(|| username.to_string()),
            server_id: opt_string(&auth.server_id).or_else(|| opt_string(&info.id)),
            server_name: opt_string(&info.server_name),
            server_version: opt_string(&info.version),
            is_emby: self.is_emby || is_emby_product(info),
            device_id: DEFAULT_DEVICE_ID.to_string(),
            auth_mode: "password".to_string(),
        };
        self.session = Some(session.clone());
        Ok(session)
    }

    pub fn login_api_key(&mut self, base_url: &str, info: &PublicSystemInfo, api_key: &str, preferred_user: &str) -> MoosyncResult<SavedSession> {
        let normalized = normalize_server_url(base_url)?;
        let cfg = self.config_for(&normalized, Some(api_key), DEFAULT_DEVICE_ID, None);
        let users = block_on(user_api::get_users(&cfg, GetUsersParams::default())).map_err(api_err)?;
        let wanted = preferred_user.trim();
        let chosen = if wanted.is_empty() {
            users.first()
        } else {
            users.iter().find(|u| opt_str(&u.name).is_some_and(|n| n.eq_ignore_ascii_case(wanted))).or_else(|| users.first())
        }
        .cloned()
        .ok_or("No users accessible with API key")?;
        let session = SavedSession {
            server_url: normalized,
            access_token: api_key.to_string(),
            user_id: chosen.id.filter(|id| !id.is_empty()).ok_or("Selected user missing id")?,
            username: opt_string(&chosen.name).unwrap_or_else(|| "API Key User".to_string()),
            server_id: opt_string(&info.id),
            server_name: opt_string(&info.server_name),
            server_version: opt_string(&info.version),
            is_emby: self.is_emby || is_emby_product(info),
            device_id: DEFAULT_DEVICE_ID.to_string(),
            auth_mode: "api_key".to_string(),
        };
        self.session = Some(session.clone());
        Ok(session)
    }

    pub fn start_quick_connect(&mut self, base_url: &str, info: &PublicSystemInfo) -> MoosyncResult<(String, String)> {
        let normalized = normalize_server_url(base_url)?;
        if is_emby_product(info) {
            return Err("Quick Connect is not available on Emby".into());
        }
        let cfg = self.config_for(&normalized, None, DEFAULT_DEVICE_ID, None);
        if !block_on(authentication_api::get_quick_connect_enabled(&cfg)).unwrap_or(false) {
            return Err("Quick Connect is not enabled on this server".into());
        }
        let res = block_on(authentication_api::initiate_quick_connect(&cfg)).map_err(api_err)?;
        let secret = res.secret.filter(|s| !s.is_empty()).ok_or("Missing Quick Connect secret")?;
        let code = res.code.filter(|c| !c.is_empty()).ok_or("Missing Quick Connect code")?;
        let url = build_quick_connect_url(&normalized);
        self.pending_qc = Some(PendingQuickConnect { secret, server_url: normalized, server_info: info.clone() });
        Ok((url, code))
    }

    pub fn complete_quick_connect(&mut self) -> MoosyncResult<SavedSession> {
        let pending = self.pending_qc.clone().ok_or("No pending Quick Connect session")?;
        let cfg = self.config_for(&pending.server_url, None, DEFAULT_DEVICE_ID, None);
        let state = block_on(authentication_api::get_quick_connect_state(
            &cfg,
            GetQuickConnectStateParams { secret: pending.secret.clone() },
        ))
        .map_err(api_err)?;
        if !state.authenticated.unwrap_or(false) {
            return Err("Quick Connect has not been approved yet.".into());
        }
        let auth = block_on(authentication_api::authenticate_with_quick_connect(
            &cfg,
            AuthenticateWithQuickConnectParams {
                quick_connect_dto: QuickConnectDto::new(pending.secret),
            },
        ))
        .map_err(api_err)?;
        let token = opt_string(&auth.access_token).filter(|t| !t.is_empty()).ok_or("Missing access token")?;
        let user = auth.user.flatten().ok_or("Missing user object")?;
        let session = SavedSession {
            server_url: pending.server_url,
            access_token: token,
            user_id: user.id.filter(|id| !id.is_empty()).ok_or("Missing user id")?,
            username: opt_string(&user.name).unwrap_or_else(|| "User".to_string()),
            server_id: opt_string(&auth.server_id).or_else(|| opt_string(&pending.server_info.id)),
            server_name: opt_string(&pending.server_info.server_name),
            server_version: opt_string(&pending.server_info.version),
            is_emby: false,
            device_id: DEFAULT_DEVICE_ID.to_string(),
            auth_mode: "quick_connect".to_string(),
        };
        self.pending_qc = None;
        self.session = Some(session.clone());
        Ok(session)
    }

    pub fn logout(&mut self) {
        if let Some(session) = self.session.take() {
            if session.auth_mode != "api_key" {
                let _ = block_on(session_api::report_session_ended(&self.session_config(&session)));
            }
        }
        self.pending_qc = None;
        self.libraries.clear();
    }

    pub fn fetch_music_libraries(&mut self) -> MoosyncResult<Vec<(String, String)>> {
        let session = self.require_session()?.clone();
        let cfg = self.session_config(&session);
        let resp = block_on(user_view_api::get_user_views(
            &cfg,
            GetUserViewsParams { user_id: Some(session.user_id), ..Default::default() },
        ))
        .map_err(api_err)?;
        let libs: Vec<(String, String)> = resp
            .items
            .unwrap_or_default()
            .into_iter()
            .filter(|v| v.collection_type == Some(Some(CollectionType::Music)))
            .filter_map(|v| Some((v.id?, opt_string(&v.name).unwrap_or_else(|| "Music".to_string()))))
            .collect();
        self.libraries = libs.clone();
        Ok(libs)
    }

    pub fn search(&self, query: &str, library_id: Option<&str>) -> MoosyncResult<SearchResult> {
        let session = self.require_session()?;
        let cfg = self.session_config(session);
        let q = Some(query.trim().to_string());
        let parent_id = library_id.map(str::to_string);
        let uid = Some(session.user_id.clone());

        let songs = block_on(library_api::get_items(&cfg, GetItemsParams {
            user_id: uid.clone(), include_item_types: Some(vec![BaseItemKind::Audio]), recursive: Some(true),
            search_term: q.clone(), limit: Some(30), fields: Some(item_fields()), parent_id: parent_id.clone(),
            enable_user_data: Some(true), enable_total_record_count: Some(true), ..Default::default()
        })).map_err(api_err)?;
        let albums = block_on(library_api::get_items(&cfg, GetItemsParams {
            user_id: uid.clone(), include_item_types: Some(vec![BaseItemKind::MusicAlbum]), recursive: Some(true),
            search_term: q.clone(), limit: Some(20), fields: Some(item_fields()), parent_id,
            enable_user_data: Some(true), enable_total_record_count: Some(true), ..Default::default()
        })).map_err(api_err)?;
        let artists = block_on(artist_api::get_artists(&cfg, GetArtistsParams {
            user_id: uid.clone(), search_term: q.clone(), limit: Some(20), fields: Some(artist_fields()),
            enable_total_record_count: Some(true), ..Default::default()
        })).map_err(api_err)?;
        let playlists = block_on(library_api::get_items(&cfg, GetItemsParams {
            user_id: uid, include_item_types: Some(vec![BaseItemKind::Playlist]), recursive: Some(true),
            search_term: q, limit: Some(20), fields: Some(playlist_fields()),
            enable_total_record_count: Some(true), ..Default::default()
        })).map_err(api_err)?;

        Ok(SearchResult {
            songs: songs.items.unwrap_or_default().iter().map(|i| map_song(&session.server_url, i)).collect(),
            albums: albums.items.unwrap_or_default().iter().map(|i| map_album(&session.server_url, i)).collect(),
            artists: artists.items.unwrap_or_default().iter().map(|i| map_artist(&session.server_url, i)).collect(),
            playlists: playlists.items.unwrap_or_default().iter()
                .filter(|p| p.media_type.is_none_or(|m| m == MediaType::Audio || m == MediaType::Unknown))
                .map(|i| map_playlist(&session.server_url, i)).collect(),
            genres: Vec::new(),
        })
    }

    pub fn get_playlists(&self, include_virtual: bool) -> MoosyncResult<Vec<Playlist>> {
        let session = self.require_session()?;
        let cfg = self.session_config(session);
        let resp = block_on(library_api::get_items(&cfg, GetItemsParams {
            user_id: Some(session.user_id.clone()),
            include_item_types: Some(vec![BaseItemKind::Playlist]),
            recursive: Some(true),
            fields: Some(playlist_fields()),
            sort_by: Some(vec![ItemSortBy::SortName]),
            sort_order: Some(vec![SortOrder::Ascending]),
            enable_total_record_count: Some(true),
            ..Default::default()
        }))
        .map_err(api_err)?;
        let mut out = if include_virtual { virtual_playlists() } else { Vec::new() };
        out.extend(
            resp.items.unwrap_or_default().iter()
                .filter(|p| p.media_type.is_none_or(|m| m == MediaType::Audio || m == MediaType::Unknown))
                .map(|i| map_playlist(&session.server_url, i)),
        );
        Ok(out)
    }

    pub fn get_playlist_items(&self, raw_id: &str, library_id: Option<&str>, start: u64, limit: u64) -> MoosyncResult<(Vec<Song>, u64)> {
        let session = self.require_session()?;
        let cfg = self.session_config(session);
        let id = strip_item_id(raw_id);
        let (start_i32, limit_i32) = (Some(start as i32), Some(limit as i32));
        let uid = Some(session.user_id.clone());

        let resp = match id.as_str() {
            VIRTUAL_ALL_SONGS => block_on(library_api::get_items(&cfg, GetItemsParams {
                user_id: uid, include_item_types: Some(vec![BaseItemKind::Audio]), recursive: Some(true),
                parent_id: library_id.map(str::to_string), start_index: start_i32, limit: limit_i32,
                sort_by: Some(vec![ItemSortBy::SortName]), sort_order: Some(vec![SortOrder::Ascending]),
                fields: Some(item_fields()), enable_user_data: Some(true), enable_total_record_count: Some(true),
                ..Default::default()
            })).map_err(api_err)?,
            VIRTUAL_FAVORITES => block_on(library_api::get_items(&cfg, GetItemsParams {
                user_id: uid, include_item_types: Some(vec![BaseItemKind::Audio]), recursive: Some(true),
                parent_id: library_id.map(str::to_string), start_index: start_i32, limit: limit_i32,
                filters: Some(vec![ItemFilter::IsFavorite]), sort_by: Some(vec![ItemSortBy::SortName]),
                sort_order: Some(vec![SortOrder::Ascending]), fields: Some(item_fields()),
                enable_user_data: Some(true), enable_total_record_count: Some(true), ..Default::default()
            })).map_err(api_err)?,
            VIRTUAL_RECENTLY_ADDED => block_on(library_api::get_items(&cfg, GetItemsParams {
                user_id: uid, include_item_types: Some(vec![BaseItemKind::Audio]), recursive: Some(true),
                parent_id: library_id.map(str::to_string), start_index: start_i32, limit: limit_i32,
                sort_by: Some(vec![ItemSortBy::DateCreated]), sort_order: Some(vec![SortOrder::Descending]),
                fields: Some(item_fields()), enable_user_data: Some(true), enable_total_record_count: Some(true),
                ..Default::default()
            })).map_err(api_err)?,
            VIRTUAL_MOST_PLAYED => block_on(library_api::get_items(&cfg, GetItemsParams {
                user_id: uid, include_item_types: Some(vec![BaseItemKind::Audio]), recursive: Some(true),
                parent_id: library_id.map(str::to_string), start_index: start_i32, limit: limit_i32,
                sort_by: Some(vec![ItemSortBy::PlayCount]), sort_order: Some(vec![SortOrder::Descending]),
                fields: Some(item_fields()), enable_user_data: Some(true), enable_total_record_count: Some(true),
                ..Default::default()
            })).map_err(api_err)?,
            _ => block_on(playlist_api::get_playlist_items(&cfg, GetPlaylistItemsParams {
                playlist_id: id, user_id: uid, start_index: start_i32, limit: limit_i32,
                fields: Some(item_fields()), enable_user_data: Some(true), ..Default::default()
            })).map_err(api_err)?,
        };
        let total = total_count(resp.total_record_count);
        Ok((resp.items.unwrap_or_default().iter().map(|i| map_song(&session.server_url, i)).collect(), total))
    }

    pub fn get_album_items(&self, album: &Album, start: u64, limit: u64) -> MoosyncResult<(Vec<Song>, u64)> {
        let session = self.require_session()?;
        let cfg = self.session_config(session);
        let resolved_id = match self.resolve_entity_id(album.album_id.as_deref(), album.extension.as_deref()) {
            Some(id) => id,
            None => {
                let name = album.album_name.as_deref().unwrap_or("").trim();
                if name.is_empty() { return Ok((Vec::new(), 0)); }
                let found = block_on(library_api::get_items(&cfg, GetItemsParams {
                    user_id: Some(session.user_id.clone()), include_item_types: Some(vec![BaseItemKind::MusicAlbum]),
                    recursive: Some(true), search_term: Some(name.to_string()), limit: Some(10), ..Default::default()
                })).map_err(api_err)?.items.unwrap_or_default();
                let artist = album.album_artist.as_deref().unwrap_or("").trim();
                let hit = found.iter().find(|i| opt_str(&i.name).is_some_and(|n| n.eq_ignore_ascii_case(name)) && (artist.is_empty() || opt_str(&i.album_artist).is_some_and(|a| a.eq_ignore_ascii_case(artist))))
                    .or_else(|| found.iter().find(|i| opt_str(&i.name).is_some_and(|n| n.eq_ignore_ascii_case(name))));
                match hit.and_then(|m| m.id.clone()) { Some(id) => id, None => return Ok((Vec::new(), 0)) }
            }
        };
        let sort_by = Some(vec![ItemSortBy::ParentIndexNumber, ItemSortBy::IndexNumber, ItemSortBy::SortName]);
        let resp = block_on(library_api::get_items(&cfg, GetItemsParams {
            user_id: Some(session.user_id.clone()), parent_id: Some(resolved_id.clone()),
            include_item_types: Some(vec![BaseItemKind::Audio]), recursive: Some(true), sort_by: sort_by.clone(),
            start_index: Some(start as i32), limit: Some(limit as i32), fields: Some(item_fields()),
            enable_user_data: Some(true), enable_total_record_count: Some(true), ..Default::default()
        })).map_err(api_err)?;
        if !resp.items.as_deref().unwrap_or(&[]).is_empty() {
            let total = total_count(resp.total_record_count);
            return Ok((resp.items.unwrap_or_default().iter().map(|i| map_song(&session.server_url, i)).collect(), total));
        }
        let fb = block_on(library_api::get_items(&cfg, GetItemsParams {
            user_id: Some(session.user_id.clone()), album_ids: Some(vec![resolved_id]),
            include_item_types: Some(vec![BaseItemKind::Audio]), recursive: Some(true), sort_by,
            start_index: Some(start as i32), limit: Some(limit as i32), fields: Some(item_fields()),
            enable_user_data: Some(true), enable_total_record_count: Some(true), ..Default::default()
        })).map_err(api_err)?;
        let total = total_count(fb.total_record_count);
        Ok((fb.items.unwrap_or_default().iter().map(|i| map_song(&session.server_url, i)).collect(), total))
    }

    pub fn get_artist_items(&self, artist: &Artist, start: u64, limit: u64) -> MoosyncResult<(Vec<Song>, u64)> {
        let session = self.require_session()?;
        let cfg = self.session_config(session);
        let resolved_id = match self.resolve_entity_id(artist.artist_id.as_deref(), artist.extension.as_deref()) {
            Some(id) => id,
            None => {
                let name = artist.artist_name.as_deref().unwrap_or("").trim();
                if name.is_empty() { return Ok((Vec::new(), 0)); }
                let found = block_on(artist_api::get_artists(&cfg, GetArtistsParams {
                    user_id: Some(session.user_id.clone()), search_term: Some(name.to_string()),
                    limit: Some(10), ..Default::default()
                })).map_err(api_err)?.items.unwrap_or_default();
                match found.iter().find(|i| opt_str(&i.name).is_some_and(|n| n.eq_ignore_ascii_case(name))).and_then(|m| m.id.clone()) {
                    Some(id) => id, None => return Ok((Vec::new(), 0)),
                }
            }
        };
        let sort_by = Some(vec![ItemSortBy::Album, ItemSortBy::ParentIndexNumber, ItemSortBy::IndexNumber, ItemSortBy::SortName]);
        let resp = block_on(library_api::get_items(&cfg, GetItemsParams {
            user_id: Some(session.user_id.clone()), artist_ids: Some(vec![resolved_id.clone()]),
            include_item_types: Some(vec![BaseItemKind::Audio]), recursive: Some(true), sort_by: sort_by.clone(),
            start_index: Some(start as i32), limit: Some(limit as i32), fields: Some(item_fields()),
            enable_user_data: Some(true), enable_total_record_count: Some(true), ..Default::default()
        })).map_err(api_err)?;
        if !resp.items.as_deref().unwrap_or(&[]).is_empty() {
            let total = total_count(resp.total_record_count);
            return Ok((resp.items.unwrap_or_default().iter().map(|i| map_song(&session.server_url, i)).collect(), total));
        }
        let fb = block_on(library_api::get_items(&cfg, GetItemsParams {
            user_id: Some(session.user_id.clone()), album_artist_ids: Some(vec![resolved_id]),
            include_item_types: Some(vec![BaseItemKind::Audio]), recursive: Some(true), sort_by,
            start_index: Some(start as i32), limit: Some(limit as i32), fields: Some(item_fields()),
            enable_user_data: Some(true), enable_total_record_count: Some(true), ..Default::default()
        })).map_err(api_err)?;
        let total = total_count(fb.total_record_count);
        Ok((fb.items.unwrap_or_default().iter().map(|i| map_song(&session.server_url, i)).collect(), total))
    }

    fn resolve_entity_id(&self, raw_id: Option<&str>, extension: Option<&str>) -> Option<String> {
        let raw = raw_id.filter(|s| !s.is_empty())?;
        let cleaned = strip_item_id(raw);
        let ours = raw.contains("jellyfin") || raw.contains("emby") || extension.is_some_and(|e| e.contains("jellyfin"));
        (!cleaned.is_empty() && ours).then_some(cleaned)
    }

    pub fn get_item(&self, raw_id: &str) -> MoosyncResult<BaseItemDto> {
        let session = self.require_session()?;
        let id = strip_item_id(raw_id);
        if id.is_empty() { return Err("Empty item ID".into()); }
        block_on(library_api::get_item(
            &self.session_config(session),
            GetItemParams { item_id: id, user_id: Some(session.user_id.clone()) },
        ))
        .map_err(api_err)
    }

    pub fn resolve_item_as_search(&self, raw_id: &str) -> MoosyncResult<SearchResult> {
        let session = self.require_session()?;
        let id = strip_item_id(raw_id);
        if id.is_empty() {
            return Ok(SearchResult::default());
        }
        let item = match block_on(library_api::get_item(
            &self.session_config(session),
            GetItemParams {
                item_id: id,
                user_id: Some(session.user_id.clone()),
            },
        )) {
            Ok(dto) => dto,
            Err(err) if is_api_404(&err) => return Ok(SearchResult::default()),
            Err(err) => return Err(api_err(err)),
        };
        let mut res = SearchResult::default();
        match item.r#type {
            Some(BaseItemKind::Audio) => res.songs.push(map_song(&session.server_url, &item)),
            Some(BaseItemKind::MusicAlbum) => {
                res.albums.push(map_album(&session.server_url, &item));
            }
            Some(BaseItemKind::MusicArtist) => {
                res.artists.push(map_artist(&session.server_url, &item));
            }
            Some(BaseItemKind::Playlist) => {
                res.playlists.push(map_playlist(&session.server_url, &item));
            }
            _ => {}
        }
        Ok(res)
    }

    pub fn find_song(&self, title: &str, artist: &str) -> MoosyncResult<Option<BaseItemDto>> {
        let session = self.require_session()?;
        let items = block_on(library_api::get_items(&self.session_config(session), GetItemsParams {
            user_id: Some(session.user_id.clone()), include_item_types: Some(vec![BaseItemKind::Audio]),
            recursive: Some(true), search_term: Some(title.trim().to_string()), limit: Some(10),
            fields: Some(item_fields()), enable_user_data: Some(true), ..Default::default()
        })).map_err(api_err)?.items.unwrap_or_default();
        let (title_l, artist_l) = (title.trim().to_lowercase(), artist.trim().to_lowercase());
        let exact = items.iter().find(|i| {
            opt_str(&i.name).is_some_and(|n| n.trim().to_lowercase() == title_l)
                && (artist_l.is_empty()
                    || opt_slice(&i.artists).iter().any(|a| a.trim().to_lowercase() == artist_l)
                    || opt_slice(&i.artist_items).iter().any(|a| opt_str(&a.name).is_some_and(|n| n.trim().to_lowercase() == artist_l)))
        });
        Ok(exact.cloned().or_else(|| items.into_iter().find(|i| opt_str(&i.name).is_some_and(|n| n.trim().to_lowercase() == title_l))))
    }

    pub fn get_instant_mix(&self, raw_id: &str, limit: u64) -> MoosyncResult<Vec<Song>> {
        let session = self.require_session()?;
        let cfg = self.session_config(session);
        let id = strip_item_id(raw_id);
        if let Ok(resp) = block_on(instant_mix_api::get_instant_mix_from_item(&cfg, GetInstantMixFromItemParams {
            item_id: id.clone(), user_id: Some(session.user_id.clone()), limit: Some(limit as i32),
            fields: Some(item_fields()), enable_user_data: Some(true), ..Default::default()
        })) {
            let items = resp.items.unwrap_or_default();
            if !items.is_empty() {
                return Ok(items.iter().map(|i| map_song(&session.server_url, i)).collect());
            }
        }
        let similar = block_on(library_api::get_similar_items(&cfg, GetSimilarItemsParams {
            item_id: id, user_id: Some(session.user_id.clone()), limit: Some(limit as i32),
            fields: Some(item_fields()), ..Default::default()
        })).map_err(api_err)?;
        Ok(similar.items.unwrap_or_default().iter().map(|i| map_song(&session.server_url, i)).collect())
    }

    pub fn get_seed_ids(&self, limit: u64) -> MoosyncResult<Vec<String>> {
        let session = self.require_session()?;
        let cfg = self.session_config(session);
        let fav = block_on(library_api::get_items(&cfg, GetItemsParams {
            user_id: Some(session.user_id.clone()), include_item_types: Some(vec![BaseItemKind::Audio]),
            recursive: Some(true), filters: Some(vec![ItemFilter::IsFavoriteOrLikes]),
            sort_by: Some(vec![ItemSortBy::DatePlayed, ItemSortBy::Random]), limit: Some(limit as i32),
            ..Default::default()
        })).map_err(api_err)?;
        let ids: Vec<String> = fav.items.unwrap_or_default().into_iter().filter_map(|i| i.id).collect();
        if !ids.is_empty() { return Ok(ids); }
        let recent = block_on(library_api::get_items(&cfg, GetItemsParams {
            user_id: Some(session.user_id.clone()), include_item_types: Some(vec![BaseItemKind::Audio]),
            recursive: Some(true), sort_by: Some(vec![ItemSortBy::DatePlayed, ItemSortBy::DateCreated]),
            sort_order: Some(vec![SortOrder::Descending]), limit: Some(limit as i32), ..Default::default()
        })).map_err(api_err)?;
        Ok(recent.items.unwrap_or_default().into_iter().filter_map(|i| i.id).collect())
    }

    pub fn get_discovery_songs(&self, limit: u64) -> MoosyncResult<Vec<Song>> {
        let session = self.require_session()?;
        let resp = block_on(library_api::get_items(&self.session_config(session), GetItemsParams {
            user_id: Some(session.user_id.clone()), include_item_types: Some(vec![BaseItemKind::Audio]),
            recursive: Some(true), sort_by: Some(vec![ItemSortBy::Random]), limit: Some(limit as i32),
            fields: Some(item_fields()), enable_user_data: Some(true), ..Default::default()
        })).map_err(api_err)?;
        Ok(resp.items.unwrap_or_default().iter().map(|i| map_song(&session.server_url, i)).collect())
    }

    pub fn get_lyrics(&self, raw_id: &str) -> MoosyncResult<Option<Lyrics>> {
        let session = self.require_session()?;
        let id = strip_item_id(raw_id);
        if id.is_empty() {
            return Ok(None);
        }
        let primary = match block_on(lyric_api::get_lyrics(
            &self.session_config(session),
            GetLyricsParams { item_id: id.clone() },
        )) {
            Ok(resp) => map_lyrics(&resp),
            Err(e) if is_api_404(&e) => None,
            Err(e) => return Err(api_err(e)),
        };
        if primary.is_some() || !self.is_emby {
            return Ok(primary);
        }

        let item = self.get_item(&id)?;
        for source in opt_slice(&item.media_sources) {
            for stream in opt_slice(&source.media_streams) {
                let codec = opt_str(&stream.codec).unwrap_or("").to_ascii_lowercase();
                if stream.r#type != Some(MediaStreamType::Lyric)
                    && !matches!(codec.as_str(), "lrc" | "txt" | "srt")
                {
                    continue;
                }
                let Some(url) = opt_str(&stream.delivery_url) else {
                    continue;
                };
                let full = if url.starts_with("http") {
                    url.to_string()
                } else {
                    format!("{}{url}", session.server_url.trim_end_matches('/'))
                };
                let req = HttpRequest::get(full).header("X-Emby-Token", &session.access_token);
                if let Ok(resp) = http_request(&req)
                    && resp.is_success()
                    && let Ok(text) = resp.text()
                    && let Ok(parsed) = parse_lrc(&text)
                    && !parsed.lines.is_empty()
                {
                    return Ok(Some(parsed));
                }
            }
        }
        Ok(None)
    }

    pub fn cover_art_urls(&self, item: &BaseItemDto) -> Vec<String> {
        let Ok(session) = self.require_session() else { return Vec::new() };
        let (high, low) = pick_item_cover_urls(&session.server_url, item);
        let mut urls = Vec::new();
        if let Some(h) = high { urls.push(h); }
        if let Some(l) = low.filter(|l| !urls.contains(l)) { urls.push(l); }
        urls
    }

    pub fn search_cover_art(&self, item_type: &str, query: &str) -> MoosyncResult<Vec<String>> {
        let session = self.require_session()?;
        let cfg = self.session_config(session);
        let items = if item_type == "MusicArtist" {
            block_on(artist_api::get_artists(&cfg, GetArtistsParams {
                user_id: Some(session.user_id.clone()), search_term: Some(query.trim().to_string()),
                limit: Some(3), fields: Some(artist_fields()), ..Default::default()
            })).map_err(api_err)?.items.unwrap_or_default()
        } else {
            let kind = if item_type == "MusicAlbum" { BaseItemKind::MusicAlbum } else { BaseItemKind::Audio };
            block_on(library_api::get_items(&cfg, GetItemsParams {
                user_id: Some(session.user_id.clone()), include_item_types: Some(vec![kind]),
                recursive: Some(true), search_term: Some(query.trim().to_string()), limit: Some(3),
                fields: Some(artist_fields()), ..Default::default()
            })).map_err(api_err)?.items.unwrap_or_default()
        };
        let mut urls = Vec::new();
        for item in &items {
            for u in self.cover_art_urls(item) {
                if !urls.contains(&u) { urls.push(u); }
            }
        }
        Ok(urls)
    }

    pub fn stream_url(&self, raw_id: &str, quality: AudioQuality) -> MoosyncResult<String> {
        let session = self.require_session()?;
        let id = strip_item_id(raw_id);
        if id.is_empty() { return Err("Empty song ID".into()); }
        Ok(build_stream_url(&session.server_url, &id, &session.user_id, &session.device_id, &session.access_token, quality))
    }

    pub fn remote_url(&self, raw_id: &str) -> MoosyncResult<String> {
        let session = self.require_session()?;
        Ok(build_remote_url(&session.server_url, &strip_item_id(raw_id), session.server_id.as_deref()))
    }

    pub fn report_playback_start(&self, item_id: &str, play_session_id: &str, quality: AudioQuality) -> MoosyncResult<()> {
        let session = self.require_session()?;
        let play_method = if quality.max_bitrate_bps().is_some() { PlayMethod::Transcode } else { PlayMethod::DirectStream };
        block_on(session_api::report_playback_start(&self.session_config(session), ReportPlaybackStartParams {
            playback_start_info: Some(PlaybackStartInfo {
                item_id: Some(strip_item_id(item_id)),
                play_session_id: Some(Some(play_session_id.to_string())),
                can_seek: Some(true),
                is_paused: Some(false),
                play_method: Some(play_method),
                ..Default::default()
            }),
        })).map_err(api_err)
    }

    pub fn report_playback_progress(&self, item_id: &str, play_session_id: &str, position_ticks: u64, is_paused: bool) -> MoosyncResult<()> {
        let session = self.require_session()?;
        block_on(session_api::report_playback_progress(&self.session_config(session), ReportPlaybackProgressParams {
            playback_progress_info: Some(PlaybackProgressInfo {
                item_id: Some(strip_item_id(item_id)),
                play_session_id: Some(Some(play_session_id.to_string())),
                position_ticks: Some(Some(i64::try_from(position_ticks).unwrap_or(i64::MAX))),
                is_paused: Some(is_paused),
                can_seek: Some(true),
                ..Default::default()
            }),
        })).map_err(api_err)
    }

    pub fn report_playback_stopped(&self, item_id: &str, play_session_id: &str, position_ticks: u64) -> MoosyncResult<()> {
        let session = self.require_session()?;
        block_on(session_api::report_playback_stopped(&self.session_config(session), ReportPlaybackStoppedParams {
            playback_stop_info: Some(PlaybackStopInfo {
                item_id: Some(strip_item_id(item_id)),
                play_session_id: Some(Some(play_session_id.to_string())),
                position_ticks: Some(Some(i64::try_from(position_ticks).unwrap_or(i64::MAX))),
                ..Default::default()
            }),
        })).map_err(api_err)
    }

    pub fn mark_played(&self, raw_id: &str) -> MoosyncResult<()> {
        let session = self.require_session()?;
        block_on(user_data_api::mark_played_item(&self.session_config(session), MarkPlayedItemParams {
            item_id: strip_item_id(raw_id), user_id: Some(session.user_id.clone()), ..Default::default()
        })).map(|_| ()).map_err(api_err)
    }

    pub fn set_favorite(&self, raw_id: &str, favorite: bool) -> MoosyncResult<()> {
        let session = self.require_session()?;
        let cfg = self.session_config(session);
        let (item_id, user_id) = (strip_item_id(raw_id), Some(session.user_id.clone()));
        if favorite {
            block_on(user_data_api::mark_favorite_item(&cfg, MarkFavoriteItemParams { item_id, user_id })).map(|_| ()).map_err(api_err)
        } else {
            block_on(user_data_api::unmark_favorite_item(&cfg, UnmarkFavoriteItemParams { item_id, user_id })).map(|_| ()).map_err(api_err)
        }
    }
}
