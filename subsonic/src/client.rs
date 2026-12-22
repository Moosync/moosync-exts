use std::collections::HashSet;

use futures::executor::block_on;
use moosync_edk::{
    types::{Album, Artist, Lyrics, Playlist, Song},
    warn,
};
use opensubsonic::{
    AlbumListOptions, AlbumListType, Auth, Client, Error as SubsonicError, RandomSongsOptions,
    Search2Options, Search3Options, StreamOptions, SubsonicErrorCode,
    data::{Child, ServerInfo},
};

use crate::config::{AuthMode, CLIENT_NAME, ConnectionStatus, SubsonicConfig, load_behavior_settings, load_config};
use crate::mapper::{
    COVER_SIZE_HIGH, map_album, map_artist, map_classic_lyrics, map_playlist, map_song,
    map_structured_lyrics,
};
use crate::matching::{build_stream_cache_key, fnv1a_hex};

pub struct SearchBundle {
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
}

pub struct SubsonicSession {
    pub config: Option<SubsonicConfig>,
    client: Option<Client>,
    connected: bool,
    username: Option<String>,
    server_info: Option<ServerInfo>,
    supports_song_lyrics: Option<bool>,
    pub status: ConnectionStatus,
    starred_ids: Option<HashSet<String>>,
}

impl SubsonicSession {
    pub fn new() -> Self {
        Self {
            config: None,
            client: None,
            connected: false,
            username: None,
            server_info: None,
            supports_song_lyrics: None,
            status: ConnectionStatus::Unconfigured(
                "Configure Server URL and credentials in extension settings".into(),
            ),
            starred_ids: None,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected && self.client.is_some()
    }

    pub fn display_username(&self) -> Option<String> {
        self.username.clone()
    }

    pub fn scrobble_enabled(&self) -> bool {
        self.config
            .as_ref()
            .is_some_and(|cfg| cfg.scrobble_enabled)
    }

    pub fn show_virtual_playlists(&self) -> bool {
        self.config
            .as_ref()
            .map_or(true, |cfg| cfg.show_virtual_playlists)
    }

    pub fn cache_namespace(&self) -> String {
        let Some(cfg) = self.config.as_ref() else {
            return "unconfigured".into();
        };
        let identity = match &cfg.auth {
            AuthMode::ApiKey(key) => format!("apikey:{}", fnv1a_hex(key)),
            AuthMode::Token { username, .. } => format!("token:{username}"),
            AuthMode::Plain { username, .. } => format!("plain:{username}"),
        };
        fnv1a_hex(&format!("{}|{identity}", cfg.server_url))
    }

    pub fn load_and_check_config(&mut self) -> bool {
        match load_config() {
            Ok(Some(cfg)) => {
                self.config = Some(cfg);
                true
            }
            Ok(None) => {
                self.disconnect();
                false
            }
            Err(err) => {
                self.status = ConnectionStatus::Error(format!("Failed to load config: {err}"));
                false
            }
        }
    }

    pub fn reload_behavior_settings(&mut self) {
        let (transcode_format, max_bitrate, scrobble_enabled, show_virtual_playlists) =
            load_behavior_settings();
        if let Some(cfg) = self.config.as_mut() {
            cfg.transcode_format = transcode_format;
            cfg.max_bitrate = max_bitrate;
            cfg.scrobble_enabled = scrobble_enabled;
            cfg.show_virtual_playlists = show_virtual_playlists;
        }
    }

    pub fn disconnect(&mut self) {
        self.config = None;
        self.client = None;
        self.connected = false;
        self.username = None;
        self.server_info = None;
        self.supports_song_lyrics = None;
        self.starred_ids = None;
        self.status = ConnectionStatus::Unconfigured(
            "Configure Server URL and credentials in extension settings".into(),
        );
    }

    pub fn connect(&mut self) -> Result<(), String> {
        let cfg = match load_config() {
            Ok(Some(cfg)) => cfg,
            Ok(None) => {
                self.disconnect();
                return Err("Subsonic server URL and credentials are not configured".into());
            }
            Err(err) => {
                let msg = format!("Failed to load Subsonic settings: {err}");
                self.status = ConnectionStatus::Error(msg.clone());
                return Err(msg);
            }
        };

        let (auth, configured_username) = match &cfg.auth {
            AuthMode::ApiKey(api_key) => (Auth::api_key(api_key.clone()), None),
            AuthMode::Token { username, password } => {
                (Auth::token(username.clone(), password.clone()), Some(username.clone()))
            }
            AuthMode::Plain { username, password } => {
                (Auth::plain(username.clone(), password.clone()), Some(username.clone()))
            }
        };

        let client = Client::new(&cfg.server_url, auth)
            .map_err(|err| {
                let msg = format!("Invalid server URL: {err}");
                self.status = ConnectionStatus::Error(msg.clone());
                msg
            })?
            .with_client_name(CLIENT_NAME);

        let server_info = match block_on(client.server_info()) {
            Ok(info) => info,
            Err(err) => {
                let msg = format_subsonic_error(&err);
                self.connected = false;
                self.client = None;
                self.status = ConnectionStatus::Error(msg.clone());
                return Err(msg);
            }
        };

        let mut supports_song_lyrics = None;
        if server_info.open_subsonic {
            match block_on(client.get_open_subsonic_extensions()) {
                Ok(exts) => {
                    supports_song_lyrics = Some(exts.iter().any(|ext| ext.name == "songLyrics"));
                }
                Err(err) => {
                    warn!("getOpenSubsonicExtensions failed: {err}");
                }
            }
        }

        let username = match configured_username {
            Some(name) => Some(name),
            None => match block_on(client.token_info()) {
                Ok(info) if !info.username.is_empty() => Some(info.username),
                Ok(_) => None,
                Err(err) => {
                    warn!("tokenInfo failed for API key auth: {err}");
                    None
                }
            },
        };

        let server_label = match (
            server_info.server_type.as_deref(),
            server_info.server_version.as_deref(),
        ) {
            (Some(st), Some(sv)) => format!("{st} {sv}"),
            (Some(st), None) => st.to_owned(),
            (None, _) => "Subsonic".to_owned(),
        };
        let os_badge = if server_info.open_subsonic {
            " (OpenSubsonic)"
        } else {
            ""
        };
        self.status = ConnectionStatus::Connected(format!("{server_label}{os_badge}"));
        self.config = Some(cfg);
        self.client = Some(client);
        self.connected = true;
        self.username = username;
        self.server_info = Some(server_info);
        self.supports_song_lyrics = supports_song_lyrics;
        self.starred_ids = None;
        Ok(())
    }

    fn require_client(&self) -> Result<&Client, String> {
        self.client
            .as_ref()
            .filter(|_| self.connected)
            .ok_or_else(|| "Not connected to a Subsonic server".to_owned())
    }

    pub fn cover_art_url(&self, cover_id: &str, size: Option<i32>) -> Option<String> {
        let client = self.client.as_ref()?;
        if cover_id.trim().is_empty() {
            return None;
        }
        client.cover_art_url(cover_id, size).ok().map(|u| u.to_string())
    }

    pub fn stream_options(&self) -> StreamOptions {
        let mut opts = StreamOptions::new().estimate_content_length(true);
        if let Some(cfg) = self.config.as_ref() {
            if let Some(fmt) = cfg.transcode_format.as_deref() {
                opts = opts.format(fmt);
            }
            if let Some(br) = cfg.max_bitrate {
                opts = opts.max_bit_rate(br as i32);
            }
        }
        opts
    }

    pub fn stream_url(&self, song_id: &str) -> Result<String, String> {
        let client = self.require_client()?;
        let opts = self.stream_options();
        client
            .stream_url(song_id, &opts)
            .map(|u| u.to_string())
            .map_err(|err| format_subsonic_error(&err))
    }

    pub fn stream_cache_key(&self, song_id: &str) -> String {
        let (fmt, br) = match self.config.as_ref() {
            Some(cfg) => (cfg.transcode_format.as_deref(), cfg.max_bitrate),
            None => (None, None),
        };
        build_stream_cache_key(song_id, fmt, br)
    }

    pub fn search_raw(
        &self,
        query: &str,
        artist_count: i32,
        album_count: i32,
        song_count: i32,
    ) -> Result<(Vec<opensubsonic::data::ArtistId3>, Vec<opensubsonic::data::AlbumId3>, Vec<Child>), String> {
        let client = self.require_client()?;
        let opts3 = Search3Options::new()
            .artist_count(artist_count)
            .album_count(album_count)
            .song_count(song_count);
        match block_on(client.search3(query, &opts3)) {
            Ok(res) => Ok((res.artist, res.album, res.song)),
            Err(err) => {
                warn!("search3 failed, falling back to search2: {err}");
                let opts2 = Search2Options::new()
                    .artist_count(artist_count)
                    .album_count(album_count)
                    .song_count(song_count);
                let res = block_on(client.search2(query, &opts2))
                    .map_err(|e| format_subsonic_error(&e))?;
                Ok((Vec::new(), Vec::new(), res.song))
            }
        }
    }

    pub fn search_mapped(
        &self,
        query: &str,
        artist_count: i32,
        album_count: i32,
        song_count: i32,
    ) -> Result<SearchBundle, String> {
        let (raw_artists, raw_albums, raw_songs) =
            self.search_raw(query, artist_count, album_count, song_count)?;
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        Ok(SearchBundle {
            songs: raw_songs.iter().map(|s| map_song(s, &cover_fn)).collect(),
            albums: raw_albums.iter().map(|a| map_album(a, &cover_fn)).collect(),
            artists: raw_artists.iter().map(|a| map_artist(a, &cover_fn)).collect(),
        })
    }

    pub fn fetch_playlists(&self) -> Result<Vec<Playlist>, String> {
        let client = self.require_client()?;
        let list = block_on(client.get_playlists(None)).map_err(|e| format_subsonic_error(&e))?;
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        Ok(list.iter().map(|pl| map_playlist(pl, &cover_fn)).collect())
    }

    pub fn fetch_playlist_songs(&self, playlist_id: &str) -> Result<Vec<Song>, String> {
        let client = self.require_client()?;
        let playlist = block_on(client.get_playlist(playlist_id))
            .map_err(|e| format_subsonic_error(&e))?;
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        Ok(playlist
            .entry
            .iter()
            .filter(|entry| !entry.is_dir)
            .map(|entry| map_song(entry, &cover_fn))
            .collect())
    }

    pub fn fetch_album_list_songs(
        &self,
        list_type: AlbumListType,
        size: usize,
        offset: usize,
    ) -> Result<(Vec<Song>, usize), String> {
        let client = self.require_client()?;
        let opts = AlbumListOptions::new()
            .size(size as i32)
            .offset(offset as i32);
        let albums = block_on(client.get_album_list2(list_type, &opts))
            .map_err(|e| format_subsonic_error(&e))?;
        let album_count = albums.len();
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        let mut songs = Vec::new();
        for album in albums {
            match self.fetch_album_children(&album.id) {
                Ok(children) => {
                    for child in children {
                        songs.push(map_song(&child, &cover_fn));
                    }
                }
                Err(err) => {
                    warn!("Failed to fetch album {} for virtual playlist: {err}", album.id);
                }
            }
        }
        Ok((songs, album_count))
    }

    pub fn fetch_starred_songs(&mut self) -> Result<Vec<Song>, String> {
        let client = self.require_client()?;
        let starred = block_on(client.get_starred2(None)).map_err(|e| format_subsonic_error(&e))?;
        let mut ids = HashSet::new();
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        let mut songs = Vec::with_capacity(starred.song.len());
        for child in &starred.song {
            ids.insert(child.id.clone());
            songs.push(map_song(child, &cover_fn));
        }
        self.starred_ids = Some(ids);
        Ok(songs)
    }

    pub fn fetch_random_songs(&self, size: usize, genre: Option<&str>) -> Result<Vec<Song>, String> {
        let client = self.require_client()?;
        let mut opts = RandomSongsOptions::new().size(size as i32);
        if let Some(genre_name) = genre.filter(|g| !g.trim().is_empty()) {
            opts = opts.genre(genre_name);
        }
        let raw = block_on(client.get_random_songs(&opts)).map_err(|e| format_subsonic_error(&e))?;
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        Ok(raw.iter().map(|s| map_song(s, &cover_fn)).collect())
    }

    pub fn fetch_similar_songs(&self, song_id: &str, count: i32) -> Result<Vec<Song>, String> {
        let client = self.require_client()?;
        let raw = match block_on(client.get_similar_songs2(song_id, Some(count))) {
            Ok(songs) if !songs.is_empty() => songs,
            _ => block_on(client.get_similar_songs(song_id, Some(count)))
                .map_err(|e| format_subsonic_error(&e))?,
        };
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        Ok(raw.iter().map(|s| map_song(s, &cover_fn)).collect())
    }

    pub fn fetch_album_children(&self, album_id: &str) -> Result<Vec<Child>, String> {
        let client = self.require_client()?;
        let mut children = match block_on(client.get_album(album_id)) {
            Ok(album) => album.song,
            Err(err) => {
                warn!("getAlbum failed for {album_id}, falling back to getMusicDirectory: {err}");
                let dir = block_on(client.get_music_directory(album_id))
                    .map_err(|e| format_subsonic_error(&e))?;
                dir.child.into_iter().filter(|c| !c.is_dir).collect()
            }
        };
        children.sort_by_key(|child| {
            (
                child.disc_number.unwrap_or(1),
                child.track.unwrap_or(i32::MAX),
            )
        });
        Ok(children)
    }

    pub fn fetch_album_songs(&self, album_id: &str) -> Result<Vec<Song>, String> {
        let children = self.fetch_album_children(album_id)?;
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        Ok(children.iter().map(|s| map_song(s, &cover_fn)).collect())
    }

    pub fn fetch_artist_songs_page(
        &self,
        artist_id: &str,
        offset: usize,
        page_size: usize,
    ) -> Result<(Vec<Song>, usize), String> {
        let client = self.require_client()?;
        let artist = block_on(client.get_artist(artist_id))
            .map_err(|e| format_subsonic_error(&e))?;
        let slice_end = (offset + page_size).min(artist.album.len());
        if offset >= slice_end {
            return Ok((Vec::new(), 0));
        }
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        let mut songs = Vec::new();
        let slice = &artist.album[offset..slice_end];
        for album in slice {
            match self.fetch_album_children(&album.id) {
                Ok(children) => {
                    for child in children {
                        songs.push(map_song(&child, &cover_fn));
                    }
                }
                Err(err) => {
                    warn!("Failed to fetch album {} for artist {artist_id}: {err}", album.id);
                }
            }
        }
        Ok((songs, slice.len()))
    }

    pub fn fetch_top_songs(&self, artist_name: &str, count: i32) -> Result<Vec<Song>, String> {
        let client = self.require_client()?;
        let raw = block_on(client.get_top_songs(artist_name, Some(count)))
            .map_err(|e| format_subsonic_error(&e))?;
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        Ok(raw.iter().map(|s| map_song(s, &cover_fn)).collect())
    }

    pub fn fetch_song_raw(&self, song_id: &str) -> Result<Child, String> {
        let client = self.require_client()?;
        block_on(client.get_song(song_id)).map_err(|e| format_subsonic_error(&e))
    }

    pub fn fetch_song_mapped(&self, song_id: &str) -> Result<Song, String> {
        let raw = self.fetch_song_raw(song_id)?;
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        Ok(map_song(&raw, &cover_fn))
    }

    pub fn fetch_cover_urls_for_artist(&self, artist_id: &str) -> Vec<String> {
        let Ok(client) = self.require_client() else {
            return Vec::new();
        };
        let mut urls = Vec::new();
        if let Ok(info) = block_on(client.get_artist_info2(artist_id, Some(0), Some(false))) {
            for candidate in [
                info.large_image_url,
                info.medium_image_url,
                info.small_image_url,
            ] {
                if let Some(url) = candidate.filter(|u| !u.trim().is_empty()) {
                    urls.push(url);
                }
            }
        }
        if let Ok(artist) = block_on(client.get_artist(artist_id)) {
            if let Some(cover_id) = artist.cover_art.as_deref()
                && let Some(url) = self.cover_art_url(cover_id, Some(COVER_SIZE_HIGH))
            {
                urls.push(url);
            }
            if let Some(url) = artist.artist_image_url.filter(|u| !u.trim().is_empty()) {
                urls.push(url);
            }
        }
        urls
    }

    pub fn fetch_lyrics(
        &self,
        subsonic_song_id: Option<&str>,
        artist: Option<&str>,
        title: Option<&str>,
    ) -> Option<Lyrics> {
        let client = self.require_client().ok()?;

        if let Some(song_id) = subsonic_song_id
            && self.supports_song_lyrics != Some(false)
        {
            match block_on(client.get_lyrics_by_song_id(song_id, None)) {
                Ok(list) => {
                    if let Some(lyrics) = map_structured_lyrics(&list.structured_lyrics) {
                        return Some(lyrics);
                    }
                }
                Err(err) => {
                    warn!("getLyricsBySongId failed for {song_id}: {err}");
                }
            }
        }

        if artist.is_some() || title.is_some() {
            match block_on(client.get_lyrics(artist, title)) {
                Ok(classic) => {
                    if let Some(lyrics) = map_classic_lyrics(&classic) {
                        return Some(lyrics);
                    }
                }
                Err(err) => {
                    warn!("getLyrics failed: {err}");
                }
            }
        }

        None
    }

    pub fn scrobble(&self, song_id: &str, time_ms: Option<i64>, submission: bool) -> Result<(), String> {
        let client = self.require_client()?;
        block_on(client.scrobble(song_id, time_ms, Some(submission)))
            .map_err(|e| format_subsonic_error(&e))
    }

    pub fn is_song_starred(&mut self, song_id: &str) -> bool {
        if self.starred_ids.is_none()
            && let Err(err) = self.fetch_starred_songs()
        {
            warn!("Failed to lazily load starred songs: {err}");
            return false;
        }
        self.starred_ids
            .as_ref()
            .is_some_and(|set| set.contains(song_id))
    }

    pub fn star_song(&mut self, song_id: &str) -> Result<(), String> {
        let client = self.require_client()?;
        block_on(client.star(&[song_id], &[], &[])).map_err(|e| format_subsonic_error(&e))?;
        if let Some(set) = self.starred_ids.as_mut() {
            set.insert(song_id.to_owned());
        }
        Ok(())
    }

    pub fn unstar_song(&mut self, song_id: &str) -> Result<(), String> {
        let client = self.require_client()?;
        block_on(client.unstar(&[song_id], &[], &[])).map_err(|e| format_subsonic_error(&e))?;
        if let Some(set) = self.starred_ids.as_mut() {
            set.remove(song_id);
        }
        Ok(())
    }
}

fn format_subsonic_error(err: &SubsonicError) -> String {
    if let SubsonicError::Api(api_err) = err {
        return match SubsonicErrorCode::from_code(api_err.code) {
            Some(SubsonicErrorCode::WrongCredentials) => {
                "Invalid username or password".to_owned()
            }
            Some(SubsonicErrorCode::TokenAuthNotSupported) => {
                "Token authentication is not supported by this server (e.g. LDAP). Enable Legacy Authentication in Subsonic extension settings.".to_owned()
            }
            Some(SubsonicErrorCode::InvalidApiKey) => {
                "Invalid or revoked OpenSubsonic API key".to_owned()
            }
            Some(SubsonicErrorCode::AuthMechanismNotSupported) => {
                "Selected authentication method is not supported by this server".to_owned()
            }
            _ => format!("Subsonic error {}: {}", api_err.code, api_err.message),
        };
    }
    err.to_string()
}
