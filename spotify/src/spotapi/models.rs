use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub(super) struct ClientTokenRequest<'a> {
    pub(super) client_data: ClientData<'a>,
}

#[derive(Serialize)]
pub(super) struct ClientData<'a> {
    pub(super) client_version: &'static str,
    pub(super) client_id: &'a str,
    pub(super) js_sdk_data: JsSdkData,
}

#[derive(Serialize)]
pub(super) struct JsSdkData {
    pub(super) device_brand: &'static str,
    pub(super) device_model: &'static str,
    pub(super) os: &'static str,
    pub(super) os_version: &'static str,
    pub(super) device_id: &'static str,
}

#[derive(Serialize)]
pub(super) struct PathfinderRequest<'a, V: Serialize> {
    pub(super) variables: &'a V,
    #[serde(rename = "operationName")]
    pub(super) operation_name: &'static str,
    pub(super) extensions: PathfinderExtensions<'a>,
}

#[derive(Serialize)]
pub(super) struct PathfinderExtensions<'a> {
    #[serde(rename = "persistedQuery")]
    pub(super) persisted_query: PersistedQuery<'a>,
}

#[derive(Serialize)]
pub(super) struct PersistedQuery<'a> {
    pub(super) version: u8,
    #[serde(rename = "sha256Hash")]
    pub(super) sha256_hash: &'a str,
}

#[derive(Serialize)]
pub(super) struct ExtendPlaylistRequest<'a> {
    #[serde(rename = "playlistURI")]
    pub(super) playlist_uri: &'a str,
    #[serde(rename = "trackSkipIDs")]
    pub(super) track_skip_ids: &'a [String],
    #[serde(rename = "numResults")]
    pub(super) num_results: usize,
}

#[derive(Serialize)]
pub(super) struct SearchDesktopVariables<'a> {
    #[serde(rename = "searchTerm")]
    pub(super) search_term: &'a str,
    pub(super) offset: u32,
    pub(super) limit: u32,
    #[serde(rename = "numberOfTopResults")]
    pub(super) number_of_top_results: u32,
    #[serde(rename = "includeAudiobooks")]
    pub(super) include_audiobooks: bool,
    #[serde(rename = "includeArtistHasConcertsField")]
    pub(super) include_artist_has_concerts_field: bool,
    #[serde(rename = "includePreReleases")]
    pub(super) include_pre_releases: bool,
    #[serde(rename = "includeAlbumPreReleases")]
    pub(super) include_album_pre_releases: bool,
    #[serde(rename = "includeAuthors")]
    pub(super) include_authors: bool,
    #[serde(rename = "includeEpisodeContentRatingsV2")]
    pub(super) include_episode_content_ratings_v2: bool,
}

#[derive(Serialize)]
pub(super) struct GetTrackVariables<'a> {
    pub(super) uri: &'a str,
}

#[derive(Serialize)]
pub(super) struct GetAlbumVariables<'a> {
    pub(super) uri: &'a str,
    pub(super) locale: &'static str,
    pub(super) offset: u32,
    pub(super) limit: u32,
}

#[derive(Serialize)]
pub(super) struct FetchPlaylistVariables<'a> {
    pub(super) uri: &'a str,
    pub(super) offset: u32,
    pub(super) limit: u32,
    #[serde(rename = "enableWatchFeedEntrypoint")]
    pub(super) enable_watch_feed_entrypoint: bool,
    #[serde(rename = "includeEpisodeContentRatingsV2")]
    pub(super) include_episode_content_ratings_v2: bool,
}

#[derive(Serialize)]
pub(super) struct ArtistOverviewVariables<'a> {
    pub(super) uri: &'a str,
    pub(super) locale: &'static str,
}

#[derive(Debug, Deserialize)]
pub(super) struct OpenTokenResponse {
    #[serde(rename = "accessToken")]
    pub(super) access_token: String,
    #[serde(rename = "clientId")]
    pub(super) client_id: String,
    #[serde(rename = "accessTokenExpirationTimestampMs")]
    pub(super) expires_at_ms: i64,
}

#[derive(Debug, Deserialize)]
pub(super) struct ClientTokenResponse {
    pub(super) granted_token: GrantedToken,
}

#[derive(Debug, Deserialize)]
pub(super) struct GrantedToken {
    pub(super) token: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct RadioResponse {
    #[serde(rename = "mediaItems", default)]
    pub(super) media_items: Vec<RadioMediaItem>,
}

#[derive(Debug, Deserialize)]
pub(super) struct RadioMediaItem {
    pub(super) uri: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ExtendPlaylistResponse {
    #[serde(rename = "recommendedTracks", default)]
    pub(super) recommended_tracks: Vec<ExtendTrack>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ExtendTrack {
    pub(super) id: String,
    #[serde(rename = "originalId")]
    pub(super) original_id: Option<String>,
    pub(super) name: String,
    #[serde(default)]
    pub(super) artists: Vec<ExtendArtist>,
    pub(super) album: Option<ExtendAlbum>,
    #[serde(default)]
    pub(super) duration: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ExtendArtist {
    pub(super) id: Option<String>,
    pub(super) name: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ExtendAlbum {
    pub(super) id: Option<String>,
    pub(super) name: Option<String>,
    #[serde(rename = "largeImageUrl")]
    pub(super) large_image_url: Option<String>,
    #[serde(rename = "imageUrl")]
    pub(super) image_url: Option<String>,
}
