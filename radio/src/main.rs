use std::collections::HashMap;

use futures::executor::block_on;
use moosync_edk::{
    MoosyncError, MoosyncResult,
    api::{Provider, duration_to_proto},
    cache::{get_cache, set_cache_with_ttl},
    error,
    handler::register_extension,
    info,
    types::{
        InnerSong, PlaybackUrl, RequestedSearchResultRequest, RequestedSearchResultResponse, Song,
        SongType,
    },
    warn,
};
use radiobrowser::{ApiStation, RadioBrowserAPI};

mod url_parser;

const SEARCH_CACHE_PREFIX: &str = "search:";

fn search_cache_key(query: &str) -> String {
    format!("{SEARCH_CACHE_PREFIX}{}", query.trim().to_lowercase())
}

#[derive(Debug)]
struct ParsedSearchTokens {
    country: Option<String>,
    country_code: Option<String>,
    tags: Option<Vec<String>>,
    language: Option<String>,
    name: String,
}

struct RadioExtension {
    rb: Option<RadioBrowserAPI>,
}

impl RadioExtension {
    fn new() -> Self {
        match block_on(RadioBrowserAPI::new()) {
            Ok(rb) => Self { rb: Some(rb) },
            Err(e) => {
                error!("Failed to initialize radiobrowser instance: {:?}", e);
                Self { rb: None }
            }
        }
    }

    fn parse_search_input(input: &str) -> ParsedSearchTokens {
        let mut country = None;
        let mut country_code = None;
        let mut tags = None;
        let mut language = None;
        let mut name = String::new();
        let mut rest = input.trim().trim_start_matches('"');

        while !rest.is_empty() {
            let (token, after) = match rest.find(char::is_whitespace) {
                Some(idx) => (&rest[..idx], rest[idx..].trim_start()),
                None => (rest, ""),
            };
            let clean = token.trim_end_matches('"');
            if let Some(val) = clean.strip_prefix("country:")
                && !val.is_empty()
                && country.is_none()
            {
                country = Some(val.to_string());
                rest = after.trim_start_matches('"');
            } else if let Some(val) = clean.strip_prefix("country_code:")
                && !val.is_empty()
                && country_code.is_none()
            {
                country_code = Some(val.to_string());
                rest = after.trim_start_matches('"');
            } else if let Some(val) = clean.strip_prefix("tags:")
                && !val.is_empty()
                && tags.is_none()
            {
                tags = Some(val.split(',').map(str::to_string).collect());
                rest = after.trim_start_matches('"');
            } else if let Some(val) = clean.strip_prefix("language:")
                && !val.is_empty()
                && language.is_none()
            {
                language = Some(val.to_string());
                rest = after.trim_start_matches('"');
            } else {
                name = rest.trim_end_matches('"').to_string();
                break;
            }
        }

        ParsedSearchTokens {
            country,
            country_code,
            tags,
            language,
            name,
        }
    }

    fn direct_stream_song(&self, stream_url: &str) -> Song {
        Song {
            song: Some(InnerSong {
                id: Some(format!("radio-url:{stream_url}")),
                title: Some(url_parser::derive_stream_title(stream_url)),
                duration: Some(duration_to_proto(std::time::Duration::from_secs(0))),
                r#type: SongType::Url.into(),
                url: Some(stream_url.to_string()),
                playback_url: Some(PlaybackUrl {
                    url: stream_url.to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn resolve_url_search(
        &self,
        rb: &RadioBrowserAPI,
        kind: url_parser::RadioQuery,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let songs = match kind {
            url_parser::RadioQuery::StationUuid(uuid) => {
                let mut client = rb.clone();
                let resp: Vec<ApiStation> = block_on(
                    client.send(format!("/json/stations/byuuid/{uuid}"), HashMap::new()),
                )
                .map_err(|e| MoosyncError::String(e.to_string()))?;
                self.stations_to_songs(resp)
            }
            url_parser::RadioQuery::Tag(tag) => {
                let resp = block_on(rb.get_stations().tag(tag).limit("50").send())
                    .map_err(|e| MoosyncError::String(e.to_string()))?;
                self.stations_to_songs(resp)
            }
            url_parser::RadioQuery::StreamUrl(stream_url) => {
                let mut client = rb.clone();
                let params = HashMap::from([("url".to_string(), stream_url.clone())]);
                let found = match block_on(client.send::<_, Vec<ApiStation>>(
                    "/json/stations/byurl",
                    params,
                )) {
                    Ok(stations) => stations,
                    Err(e) => {
                        warn!("Radio Browser byurl lookup failed for '{stream_url}': {e:?}");
                        Vec::new()
                    }
                };
                if found.is_empty() {
                    vec![self.direct_stream_song(&stream_url)]
                } else {
                    self.stations_to_songs(found)
                }
            }
            _ => Vec::new(),
        };
        Ok(RequestedSearchResultResponse {
            songs,
            ..Default::default()
        })
    }

    fn stations_to_songs(&self, stations: Vec<ApiStation>) -> Vec<Song> {
        stations
            .into_iter()
            .map(|s| Song {
                song: Some(InnerSong {
                    id: Some(format!("radio-{}", s.serveruuid.unwrap_or(s.url.clone()))),
                    title: Some(s.name),
                    bitrate: Some(s.bitrate as f64),
                    codec: Some(s.codec),
                    duration: Some(duration_to_proto(std::time::Duration::from_secs(0))),
                    r#type: SongType::Url.into(),
                    url: Some(s.url),
                    playback_url: Some(PlaybackUrl {
                        url: s.url_resolved,
                        ..Default::default()
                    }),
                    song_cover_path_low: Some(s.favicon),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .collect()
    }
}

moosync_edk::impl_default_traits!(
    RadioExtension: PlayerEvents, PlayerProvider, DatabaseEvents, PreferenceEvents, ContextMenu, Accounts
);

impl Provider for RadioExtension {
    fn requested_search_result(
        &self,
        req: RequestedSearchResultRequest,
    ) -> MoosyncResult<RequestedSearchResultResponse> {
        let query = req.query.trim();
        if query.is_empty() {
            return Ok(RequestedSearchResultResponse::default());
        }

        let query_kind = url_parser::classify_query(query);
        if matches!(query_kind, url_parser::RadioQuery::ForeignUrl) {
            return Ok(RequestedSearchResultResponse::default());
        }

        let cache_key = search_cache_key(query);
        if let Ok(Some(cached)) = get_cache::<RequestedSearchResultResponse>(&cache_key) {
            return Ok(cached);
        }

        let rb = self
            .rb
            .as_ref()
            .ok_or(MoosyncError::String("Radio browser not initialized".into()))?;

        if !matches!(query_kind, url_parser::RadioQuery::SearchTerm) {
            let res = self.resolve_url_search(rb, query_kind)?;
            if !res.songs.is_empty() {
                let _ = set_cache_with_ttl(&cache_key, &res, Some(86400));
            }
            return Ok(res);
        }

        let data = Self::parse_search_input(query);
        let mut builder = rb.get_stations();
        if let Some(country) = data.country {
            builder = builder.country(capitalize_first(&country));
        }
        if let Some(country_code) = data.country_code {
            builder = builder.countrycode(country_code.to_uppercase());
        }
        if let Some(language) = data.language {
            builder = builder.language(language);
        }
        if let Some(tags) = data.tags {
            builder = builder.tag_list(tags.iter().map(String::as_str).collect());
        }
        if !data.name.is_empty() {
            builder = builder.name(data.name);
        }

        builder = builder.limit("50");

        let resp = block_on(builder.send()).map_err(|e| MoosyncError::String(e.to_string()))?;
        let res = RequestedSearchResultResponse {
            songs: self.stations_to_songs(resp),
            ..Default::default()
        };

        let _ = set_cache_with_ttl(&cache_key, &res, Some(86400));
        Ok(res)
    }
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    info!("Initializing RadioExtension");
    register_extension(Box::new(RadioExtension::new())).unwrap();
    info!("Initialized RadioExtension");
}

fn main() {}
