//! Session wrapper around `opensubsonic::Client` for blocking WASM command handlers.

use std::collections::HashSet;

use futures::executor::block_on;
use moosync_edk::{
    types::{Album, Artist, Lyrics, Playlist, Song},
    warn,
};
use opensubsonic::{
    AlbumListOptions, AlbumListType, Auth, Client, Error as SubsonicError, RandomSongsOptions,
    Search2Options, Search3Options, StreamOptions, SubsonicErrorCode,
    data::{AlbumId3, ArtistId3, Child, ServerInfo},
};

use crate::config::{
    AuthMode, CLIENT_NAME, ConnectionStatus, SubsonicConfig, load_behavior_settings, load_config,
};
use crate::mapper::{
    COVER_SIZE_HIGH, map_album, map_album_with_songs, map_artist, map_artist_with_albums,
    map_classic_lyrics, map_playlist, map_playlist_with_songs, map_song, map_structured_lyrics,
};
use crate::matching::{build_stream_cache_key, fnv1a_hex};

const UNCONFIGURED_MSG: &str = "Configure Server URL and credentials in extension settings";
const MAX_PAGED_SONG_LISTS: usize = 4;

pub struct SearchBundle {
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectError {
    Unconfigured,
    Failed(String),
}

pub struct SubsonicSession {
    pub config: Option<SubsonicConfig>,
    client: Option<Client>,
    connected: bool,
    username: Option<String>,
    supports_song_lyrics: Option<bool>,
    pub status: ConnectionStatus,
    starred_ids: Option<HashSet<String>>,
    paged_song_lists: Vec<(String, Vec<Song>)>,
}

impl SubsonicSession {
    /// Creates a new disconnected session in the unconfigured state.
    pub fn new() -> Self {
        Self {
            config: None,
            client: None,
            connected: false,
            username: None,
            supports_song_lyrics: None,
            status: ConnectionStatus::Unconfigured(UNCONFIGURED_MSG.into()),
            starred_ids: None,
            paged_song_lists: Vec::new(),
        }
    }

    /// Returns a cached full song list used to slice subsequent offset pages.
    pub fn get_cached_song_list(&self, key: &str) -> Option<&[Song]> {
        self.paged_song_lists
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, songs)| songs.as_slice())
    }

    /// Stores a full song list in the bounded in-memory page cache.
    pub fn put_cached_song_list(&mut self, key: String, songs: Vec<Song>) {
        if let Some(pos) = self.paged_song_lists.iter().position(|(k, _)| k == &key) {
            self.paged_song_lists.remove(pos);
        }
        self.paged_song_lists.push((key, songs));
        if self.paged_song_lists.len() > MAX_PAGED_SONG_LISTS {
            self.paged_song_lists.remove(0);
        }
    }

    /// Returns the configured Subsonic server URL, if present.
    pub fn server_url(&self) -> Option<&str> {
        self.config.as_ref().map(|cfg| cfg.server_url.as_str())
    }

    /// Returns `true` when an authenticated `opensubsonic::Client` is active.
    pub fn is_connected(&self) -> bool {
        self.connected && self.client.is_some()
    }

    /// Returns the display username for account status, if known.
    pub fn display_username(&self) -> Option<String> {
        self.username.clone()
    }

    /// Returns whether scrobbling and Now Playing reporting are enabled.
    pub fn scrobble_enabled(&self) -> bool {
        self.config
            .as_ref()
            .is_some_and(|cfg| cfg.behavior.scrobble_enabled)
    }

    /// Returns whether virtual smart playlists should be included in playlist listings.
    pub fn show_virtual_playlists(&self) -> bool {
        self.config
            .as_ref()
            .map_or(true, |cfg| cfg.behavior.show_virtual_playlists)
    }

    /// Returns a stable FNV-1a cache namespace scoped to server URL and account identity.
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

    /// Reloads transcode, scrobble, and virtual playlist settings without reconnecting.
    pub fn reload_behavior_settings(&mut self) {
        let behavior = load_behavior_settings();
        if let Some(cfg) = self.config.as_mut() {
            cfg.behavior = behavior;
        }
    }

    /// Clears active credentials, client state, and caches, resetting status to unconfigured.
    pub fn disconnect(&mut self) {
        self.config = None;
        self.client = None;
        self.connected = false;
        self.username = None;
        self.supports_song_lyrics = None;
        self.starred_ids = None;
        self.paged_song_lists.clear();
        self.status = ConnectionStatus::Unconfigured(UNCONFIGURED_MSG.into());
    }

    /// Returns whether valid server credentials are loaded (even when offline).
    pub fn has_config(&self) -> bool {
        self.config.is_some()
    }

    /// Loads saved preferences and builds the local client without pinging the server.
    pub fn load_offline(&mut self) -> Result<(), ConnectError> {
        let cfg = match load_config() {
            Ok(Some(cfg)) => cfg,
            Ok(None) => {
                self.disconnect();
                return Err(ConnectError::Unconfigured);
            }
            Err(err) => {
                let msg = format!("Failed to load Subsonic settings: {err}");
                self.status = ConnectionStatus::Error(msg.clone());
                return Err(ConnectError::Failed(msg));
            }
        };

        let (auth, configured_username) = build_client_auth(&cfg.auth);
        let client = Client::new(&cfg.server_url, auth)
            .map_err(|err| {
                let msg = format!("Invalid server URL: {err}");
                self.status = ConnectionStatus::Error(msg.clone());
                ConnectError::Failed(msg)
            })?
            .with_client_name(CLIENT_NAME);

        self.username = configured_username;
        self.config = Some(cfg);
        self.client = Some(client);
        self.connected = false;
        self.status = ConnectionStatus::Error("Offline".into());
        Ok(())
    }

    /// Loads preferences, pings the server, and detects OpenSubsonic capabilities.
    ///
    /// # Examples
    /// ```ignore
    /// match session.connect() {
    ///     Ok(()) => println!("Connected"),
    ///     Err(ConnectError::Unconfigured) => println!("Missing settings"),
    ///     Err(ConnectError::Failed(msg)) => eprintln!("{msg}"),
    /// }
    /// ```
    pub fn connect(&mut self) -> Result<(), ConnectError> {
        let cfg = match load_config() {
            Ok(Some(cfg)) => cfg,
            Ok(None) => {
                self.disconnect();
                return Err(ConnectError::Unconfigured);
            }
            Err(err) => {
                let msg = format!("Failed to load Subsonic settings: {err}");
                self.status = ConnectionStatus::Error(msg.clone());
                return Err(ConnectError::Failed(msg));
            }
        };

        let (auth, configured_username) = build_client_auth(&cfg.auth);
        let client = Client::new(&cfg.server_url, auth)
            .map_err(|err| {
                let msg = format!("Invalid server URL: {err}");
                self.status = ConnectionStatus::Error(msg.clone());
                ConnectError::Failed(msg)
            })?
            .with_client_name(CLIENT_NAME);

        let server_info = match block_on(client.server_info()) {
            Ok(info) => info,
            Err(err) => {
                let msg = format_subsonic_error(&err);
                self.connected = false;
                self.client = None;
                self.status = ConnectionStatus::Error(msg.clone());
                return Err(ConnectError::Failed(msg));
            }
        };

        self.supports_song_lyrics = detect_song_lyrics_support(&client, server_info.open_subsonic);
        self.username = resolve_username(&client, configured_username);
        self.status = ConnectionStatus::Connected(format_server_status(&server_info));
        self.config = Some(cfg);
        self.client = Some(client);
        self.connected = true;
        self.starred_ids = None;
        Ok(())
    }

    /// Builds an authenticated cover art URL for `cover_id` at an optional pixel `size`.
    pub fn cover_art_url(&self, cover_id: &str, size: Option<i32>) -> Option<String> {
        let client = self.client.as_ref()?;
        if cover_id.trim().is_empty() {
            return None;
        }
        client
            .cover_art_url(cover_id, size)
            .ok()
            .map(|url| url.to_string())
    }

    /// Builds streaming options from the active transcode format and max bitrate settings.
    pub fn stream_options(&self) -> StreamOptions {
        let mut opts = StreamOptions::new().estimate_content_length(true);
        if let Some(cfg) = self.config.as_ref() {
            if let Some(fmt) = cfg.behavior.transcode_format.as_deref() {
                opts = opts.format(fmt);
            }
            if let Some(br) = cfg.behavior.max_bitrate {
                opts = opts.max_bit_rate(br as i32);
            }
        }
        opts
    }

    /// Builds an authenticated streaming URL for `song_id` using current transcode settings.
    pub fn stream_url(&self, song_id: &str) -> Result<String, String> {
        let client = self
            .client
            .as_ref()
            .ok_or_else(|| "Not connected to a Subsonic server".to_owned())?;
        let opts = self.stream_options();
        client
            .stream_url(song_id, &opts)
            .map(|url| url.to_string())
            .map_err(|err| format_subsonic_error(&err))
    }

    /// Returns a deterministic audio-cache key for `song_id` and current transcode settings.
    pub fn stream_cache_key(&self, song_id: &str) -> String {
        let (fmt, br) = match self.config.as_ref() {
            Some(cfg) => (cfg.behavior.transcode_format.as_deref(), cfg.behavior.max_bitrate),
            None => (None, None),
        };
        build_stream_cache_key(song_id, fmt, br)
    }

    /// Executes `search3` (falling back to `search2`) and returns raw Subsonic entities.
    pub fn search_raw(
        &self,
        query: &str,
        artist_count: i32,
        album_count: i32,
        song_count: i32,
    ) -> Result<(Vec<ArtistId3>, Vec<AlbumId3>, Vec<Child>), String> {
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

    /// Executes a search query and maps matching songs, albums, and artists to Moosync types.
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

    /// Fetches all user playlists from the Subsonic server.
    pub fn fetch_playlists(&self) -> Result<Vec<Playlist>, String> {
        let client = self.require_client()?;
        let list = block_on(client.get_playlists(None)).map_err(|e| format_subsonic_error(&e))?;
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        Ok(list.iter().map(|pl| map_playlist(pl, &cover_fn)).collect())
    }

    /// Fetches non-directory tracks belonging to a playlist by raw Subsonic ID.
    pub fn fetch_playlist_songs(&self, playlist_id: &str) -> Result<Vec<Song>, String> {
        let client = self.require_client()?;
        let playlist = block_on(client.get_playlist(playlist_id))
            .map_err(|e| format_subsonic_error(&e))?;
        let entries: Vec<&Child> = playlist.entry.iter().filter(|e| !e.is_dir).collect();
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        Ok(entries.into_iter().map(|e| map_song(e, &cover_fn)).collect())
    }

    /// Fetches a page of albums by `list_type` and returns their tracks plus album count.
    ///
    /// # Examples
    /// ```ignore
    /// let (songs, album_count) = session.fetch_album_list_songs(AlbumListType::Newest, 10, 0)?;
    /// ```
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
        let songs = self.fetch_songs_for_albums(&albums, "virtual playlist");
        Ok((songs, album_count))
    }

    /// Fetches starred tracks and refreshes the session's cached starred ID set.
    pub fn fetch_starred_songs(&mut self) -> Result<Vec<Song>, String> {
        let client = self.require_client()?;
        let starred = block_on(client.get_starred2(None)).map_err(|e| format_subsonic_error(&e))?;
        self.starred_ids = Some(starred.song.iter().map(|c| c.id.clone()).collect());
        Ok(self.map_song_children(&starred.song))
    }

    /// Fetches up to `size` random songs, optionally filtered by `genre`.
    pub fn fetch_random_songs(&self, size: usize, genre: Option<&str>) -> Result<Vec<Song>, String> {
        let client = self.require_client()?;
        let mut opts = RandomSongsOptions::new().size(size as i32);
        if let Some(genre_name) = genre.filter(|g| !g.trim().is_empty()) {
            opts = opts.genre(genre_name);
        }
        let raw = block_on(client.get_random_songs(&opts)).map_err(|e| format_subsonic_error(&e))?;
        Ok(self.map_song_children(&raw))
    }

    /// Fetches similar songs via `getSimilarSongs2`, falling back to `getSimilarSongs`.
    pub fn fetch_similar_songs(&self, song_id: &str, count: i32) -> Result<Vec<Song>, String> {
        let client = self.require_client()?;
        let raw = match block_on(client.get_similar_songs2(song_id, Some(count))) {
            Ok(songs) if !songs.is_empty() => songs,
            _ => block_on(client.get_similar_songs(song_id, Some(count)))
                .map_err(|e| format_subsonic_error(&e))?,
        };
        Ok(self.map_song_children(&raw))
    }

    /// Fetches album tracks sorted by `(disc_number, track)` with `getMusicDirectory` fallback.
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

    /// Fetches all tracks for an album mapped into Moosync `Song` objects.
    pub fn fetch_album_songs(&self, album_id: &str) -> Result<Vec<Song>, String> {
        let children = self.fetch_album_children(album_id)?;
        Ok(self.map_song_children(&children))
    }

    /// Fetches a paginated slice of an artist's discography tracks, fetched album count, and total albums.
    pub fn fetch_artist_songs_page(
        &self,
        artist_id: &str,
        offset: usize,
        page_size: usize,
    ) -> Result<(Vec<Song>, usize, usize), String> {
        let client = self.require_client()?;
        let artist = block_on(client.get_artist(artist_id))
            .map_err(|e| format_subsonic_error(&e))?;
        let total_albums = artist.album.len();
        let slice_end = (offset + page_size).min(total_albums);
        if offset >= slice_end {
            return Ok((Vec::new(), 0, total_albums));
        }
        let slice = &artist.album[offset..slice_end];
        let songs = self.fetch_songs_for_albums(slice, &format!("artist {artist_id}"));
        Ok((songs, slice.len(), total_albums))
    }

    /// Fetches top songs for an artist name.
    pub fn fetch_top_songs(&self, artist_name: &str, count: i32) -> Result<Vec<Song>, String> {
        let client = self.require_client()?;
        let raw = block_on(client.get_top_songs(artist_name, Some(count)))
            .map_err(|e| format_subsonic_error(&e))?;
        Ok(self.map_song_children(&raw))
    }

    /// Fetches raw Subsonic metadata for a song by ID.
    pub fn fetch_song_raw(&self, song_id: &str) -> Result<Child, String> {
        let client = self.require_client()?;
        block_on(client.get_song(song_id)).map_err(|e| format_subsonic_error(&e))
    }

    /// Fetches a song by ID and maps it into a Moosync `Song`.
    pub fn fetch_song_mapped(&self, song_id: &str) -> Result<Song, String> {
        let raw = self.fetch_song_raw(song_id)?;
        Ok(self.map_song_child(&raw))
    }

    /// Fetches an album by ID and maps it into a Moosync `Album`.
    pub fn fetch_album_mapped(&self, album_id: &str) -> Result<Album, String> {
        let client = self.require_client()?;
        let album = block_on(client.get_album(album_id)).map_err(|e| format_subsonic_error(&e))?;
        Ok(map_album_with_songs(&album, &|id, size| {
            self.cover_art_url(id, size)
        }))
    }

    /// Fetches an artist by ID and maps it into a Moosync `Artist`.
    pub fn fetch_artist_mapped(&self, artist_id: &str) -> Result<Artist, String> {
        let client = self.require_client()?;
        let artist =
            block_on(client.get_artist(artist_id)).map_err(|e| format_subsonic_error(&e))?;
        Ok(map_artist_with_albums(&artist, &|id, size| {
            self.cover_art_url(id, size)
        }))
    }

    /// Fetches a playlist by ID and maps it into a Moosync `Playlist`.
    pub fn fetch_playlist_mapped(&self, playlist_id: &str) -> Result<Playlist, String> {
        let client = self.require_client()?;
        let playlist =
            block_on(client.get_playlist(playlist_id)).map_err(|e| format_subsonic_error(&e))?;
        Ok(map_playlist_with_songs(&playlist, &|id, size| {
            self.cover_art_url(id, size)
        }))
    }

    /// Collects candidate cover image URLs for an artist from `getArtistInfo2` and `getArtist`.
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

    /// Fetches lyrics via OpenSubsonic `getLyricsBySongId`, falling back to classic `getLyrics`.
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
                Err(err) => warn!("getLyricsBySongId failed for {song_id}: {err}"),
            }
        }

        if artist.is_some() || title.is_some() {
            match block_on(client.get_lyrics(artist, title)) {
                Ok(classic) => {
                    if let Some(lyrics) = map_classic_lyrics(&classic) {
                        return Some(lyrics);
                    }
                }
                Err(err) => warn!("getLyrics failed: {err}"),
            }
        }

        None
    }

    /// Sends a Now Playing (`submission = false`) or scrobble (`submission = true`) report.
    ///
    /// # Examples
    /// ```ignore
    /// session.scrobble("song-1", None, false)?;        // Now Playing
    /// session.scrobble("song-1", Some(1700000), true)?; // Scrobble
    /// ```
    pub fn scrobble(
        &self,
        song_id: &str,
        time_ms: Option<i64>,
        submission: bool,
    ) -> Result<(), String> {
        let client = self.require_client()?;
        block_on(client.scrobble(song_id, time_ms, Some(submission)))
            .map_err(|e| format_subsonic_error(&e))
    }

    /// Returns whether `song_id` is starred, lazily loading starred IDs on first check.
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

    /// Stars `song_id` on the server and updates the local starred cache.
    pub fn star_song(&mut self, song_id: &str) -> Result<(), String> {
        let client = self.require_client()?;
        block_on(client.star(&[song_id], &[], &[])).map_err(|e| format_subsonic_error(&e))?;
        if let Some(set) = self.starred_ids.as_mut() {
            set.insert(song_id.to_owned());
        }
        Ok(())
    }

    /// Unstars `song_id` on the server and removes it from the local starred cache.
    pub fn unstar_song(&mut self, song_id: &str) -> Result<(), String> {
        let client = self.require_client()?;
        block_on(client.unstar(&[song_id], &[], &[])).map_err(|e| format_subsonic_error(&e))?;
        if let Some(set) = self.starred_ids.as_mut() {
            set.remove(song_id);
        }
        Ok(())
    }

    /// Returns the active client reference or an error when disconnected.
    fn require_client(&self) -> Result<&Client, String> {
        self.client
            .as_ref()
            .filter(|_| self.connected)
            .ok_or_else(|| "Not connected to a Subsonic server".to_owned())
    }

    /// Maps a single Subsonic `Child` into a Moosync `Song` with session cover URLs.
    fn map_song_child(&self, child: &Child) -> Song {
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        map_song(child, &cover_fn)
    }

    /// Maps a slice of Subsonic `Child` entries into Moosync `Song` objects.
    fn map_song_children(&self, children: &[Child]) -> Vec<Song> {
        let cover_fn = |id: &str, size: Option<i32>| self.cover_art_url(id, size);
        children.iter().map(|c| map_song(c, &cover_fn)).collect()
    }

    /// Fetches and maps all tracks across `albums`, logging individual album fetch errors.
    fn fetch_songs_for_albums(&self, albums: &[AlbumId3], context: &str) -> Vec<Song> {
        let mut songs = Vec::new();
        for album in albums {
            match self.fetch_album_children(&album.id) {
                Ok(children) => songs.extend(self.map_song_children(&children)),
                Err(err) => warn!("Failed to fetch album {} for {context}: {err}", album.id),
            }
        }
        songs
    }
}

/// Converts internal `AuthMode` into `opensubsonic::Auth` and an optional display username.
fn build_client_auth(mode: &AuthMode) -> (Auth, Option<String>) {
    match mode {
        AuthMode::ApiKey(api_key) => (Auth::api_key(api_key.clone()), None),
        AuthMode::Token { username, password } => {
            (Auth::token(username.clone(), password.clone()), Some(username.clone()))
        }
        AuthMode::Plain { username, password } => {
            (Auth::plain(username.clone(), password.clone()), Some(username.clone()))
        }
    }
}

/// Checks whether an OpenSubsonic server advertises the `songLyrics` extension.
fn detect_song_lyrics_support(client: &Client, is_open_subsonic: bool) -> Option<bool> {
    if !is_open_subsonic {
        return None;
    }
    match block_on(client.get_open_subsonic_extensions()) {
        Ok(exts) => Some(exts.iter().any(|ext| ext.name == "songLyrics")),
        Err(err) => {
            warn!("getOpenSubsonicExtensions failed: {err}");
            None
        }
    }
}

/// Returns `configured_username` or queries `tokenInfo` when authenticated via API key.
fn resolve_username(client: &Client, configured_username: Option<String>) -> Option<String> {
    if configured_username.is_some() {
        return configured_username;
    }
    match block_on(client.token_info()) {
        Ok(info) if !info.username.is_empty() => Some(info.username),
        Ok(_) => None,
        Err(err) => {
            warn!("tokenInfo failed for API key auth: {err}");
            None
        }
    }
}

/// Formats a human-readable server label including an OpenSubsonic badge when applicable.
fn format_server_status(server_info: &ServerInfo) -> String {
    let label = match (
        server_info.server_type.as_deref(),
        server_info.server_version.as_deref(),
    ) {
        (Some(kind), Some(version)) => format!("{kind} {version}"),
        (Some(kind), None) => kind.to_owned(),
        (None, _) => "Subsonic".to_owned(),
    };
    if server_info.open_subsonic {
        format!("{label} (OpenSubsonic)")
    } else {
        label
    }
}

/// Maps Subsonic API error codes into actionable user-facing messages.
fn format_subsonic_error(err: &SubsonicError) -> String {
    if let SubsonicError::Api(api_err) = err {
        return match SubsonicErrorCode::from_code(api_err.code) {
            Some(SubsonicErrorCode::WrongCredentials) => "Invalid username or password".to_owned(),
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
