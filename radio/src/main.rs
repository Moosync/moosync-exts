use std::collections::HashMap;

use futures::executor::block_on;
use moosync_edk::{
    api::{
        duration_to_proto, Accounts, ContextMenu, DatabaseEvents, Extension, PlayerEvents,
        PlayerProvider, PreferenceEvents, Provider,
    },
    cache::{get_cache, set_cache_with_ttl},
    error,
    handler::register_extension,
    info,
    types::{
        InnerSong, PlaybackUrl, RequestedSearchResultRequest, RequestedSearchResultResponse, Song,
        SongType,
    },
    warn, MoosyncError, MoosyncResult,
};
use radiobrowser::{ApiStation, RadioBrowserAPI};
use regex::Regex;

mod cache_keys;
mod url_parser;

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
                // Continue without radiobrowser instance, search will fail gracefully
                Self { rb: None }
            }
        }
    }

    fn parse_search_input(&self, input: String) -> ParsedSearchTokens {
        let re = Regex::new(
                r#"^"?(?:country:(?P<country>\S+)(?:[\s"]+|$))?(?:country_code:(?P<country_code>\S+)(?:[\s"]+|$))?(?:tags:(?P<tags>\S+)(?:[\s"]+|$))?(?:language:(?P<language>\S+)(?:[\s"]+|$))?(?P<others>.*?)"?$"#
            ).unwrap();

        let caps = re
            .captures(&input)
            .expect("Input didn't match expected format");

        let country = caps
            .name("country")
            .map(|m| m.as_str().trim_end_matches('"').to_string());
        let country_code = caps
            .name("country_code")
            .map(|m| m.as_str().trim_end_matches('"').to_string());
        let tags = caps.name("tags").map(|m| {
            m.as_str()
                .trim_end_matches('"')
                .split(',')
                .map(|s| s.to_string())
                .collect()
        });
        let language = caps
            .name("language")
            .map(|m| m.as_str().trim_end_matches('"').to_string());
        let name = caps
            .name("others")
            .map_or("".to_string(), |m| m.as_str().to_string());

        let ret = ParsedSearchTokens {
            country,
            country_code,
            tags,
            language,
            name,
        };
        ret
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

impl PlayerEvents for RadioExtension {}
impl PlayerProvider for RadioExtension {}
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

        let cache_key = cache_keys::search(query);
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

        let data = self.parse_search_input(query.to_string());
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
            builder = builder.tag_list(tags.iter().map(|s| s.as_str()).collect());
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
impl DatabaseEvents for RadioExtension {}
impl PreferenceEvents for RadioExtension {}
impl ContextMenu for RadioExtension {}
impl Accounts for RadioExtension {}
impl Extension for RadioExtension {}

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
