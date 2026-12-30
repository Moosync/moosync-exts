//! WASM entry point of the Taste Explorer extension.
//!
//! Moosync's core talks to it through `custom_request`:
//!
//! | `request_id` | Payload | Purpose |
//! | --- | --- | --- |
//! | `taste_explorer/run` | see [`parse_run`] | Starts an operation |
//! | `taste_explorer/poll` | `task` | Continues a pending operation |
//!
//! The MIME type of the response says what happened:
//!
//! | `mime_type` | `data` |
//! | --- | --- |
//! | [`MIME_RESULT`] | Finished: an encoded `SearchResult` (songs and playlists) |
//! | [`MIME_PENDING`] | Not finished: the task id to poll with |
//! | [`MIME_NEED_LIBRARY`] | The saved taste is outdated: repeat the request with the library attached |
//! | [`MIME_UNKNOWN_TASK`] | The task was lost in a restart: start over |
//!
//! Songs travel as encoded bytes because the host rewrites the ids in typed
//! song responses, which would detach local songs from the user's library.

#![no_main]

use std::{
    cell::RefCell,
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    rc::Rc,
};

use base64::{Engine, prelude::BASE64_STANDARD};
use moosync_edk::{
    api::{
        Accounts, ContextMenu, DatabaseEvents, Extension, MoosyncResult, PlayerEvents,
        PlayerProvider, PreferenceEvents, Provider, host_get_cache, host_set_cache,
        register_extension,
    },
    http::{HttpRequest, batch_request_settled},
    prost::Message,
    types::{
        CustomRequest, CustomRequestResponse, GetCacheRequest, GetListeningHistoryResponse,
        SearchResult, SetCacheRequest, Song, Struct, value::Kind,
    },
    warn,
};
use taste_explorer_core::{
    runtime::{Clock, HttpQueue, Step, TaskRunner},
    service::{Library, Operation, Output, RecommendationService, Settings, SmartPlaylistInput},
    songs::song_to_metadata,
    taste::{LibraryState, Storage},
};

const REQUEST_RUN: &str = "taste_explorer/run";
const REQUEST_POLL: &str = "taste_explorer/poll";

const MIME_RESULT: &str = "application/x-protobuf";
const MIME_PENDING: &str = "application/x-moosync-pending";
const MIME_NEED_LIBRARY: &str = "application/x-moosync-need-library";
const MIME_UNKNOWN_TASK: &str = "application/x-moosync-unknown-task";

const USER_AGENT: &str = "Moosync-Recommendations/1.0 (https://moosync.app)";
const HTTP_TIMEOUT_MS: u64 = 5_000;

/// Storage Moosync keeps on disk for this extension.
struct HostStorage;

impl Storage for HostStorage {
    fn load(&self, key: &str) -> Option<Vec<u8>> {
        let request = GetCacheRequest {
            key: key.to_string(),
        };
        match host_get_cache(request) {
            Ok(response) => response.data,
            Err(error) => {
                warn!("Failed to read '{}': {:?}", key, error);
                None
            }
        }
    }

    fn save(&self, key: &str, data: &[u8], ttl_secs: u64) {
        let request = SetCacheRequest {
            key: key.to_string(),
            data: data.to_vec(),
            ttl_seconds: Some(ttl_secs),
        };
        match host_set_cache(request) {
            Ok(response) if response.success => {}
            other => warn!("Failed to save '{}': {:?}", key, other),
        }
    }
}

struct TasteExplorer {
    clock: Clock,
    service: Rc<RecommendationService>,
    tasks: RefCell<TaskRunner<Output>>,
}

impl TasteExplorer {
    fn new() -> Self {
        let clock = Clock::default();
        let http = HttpQueue::default();
        let first_task_id = RandomState::new().build_hasher().finish();
        Self {
            service: Rc::new(RecommendationService::new(
                http.clone(),
                clock.clone(),
                Box::new(HostStorage),
            )),
            tasks: RefCell::new(TaskRunner::new(http, clock.clone(), first_task_id)),
            clock,
        }
    }

    fn run(&self, payload: &Struct) -> MoosyncResult<CustomRequestResponse> {
        let (operation, settings) = parse_run(payload)?;
        let epoch = number(payload, "epoch")? as u64;
        self.service.sync_epoch(epoch);
        if let Some(output) = self.service.answer_from_cache(&operation, &settings) {
            return Ok(result_response(output));
        }
        let uses_taste = !matches!(operation, Operation::ListMixes | Operation::Enrich { .. });
        let mut session = Vec::new();
        if uses_taste {
            let state = parse_library_state(payload)?;
            if self.service.needs_library(&settings, state) {
                if !payload.fields.contains_key("library") {
                    return Ok(response(MIME_NEED_LIBRARY, Vec::new()));
                }
                self.service
                    .learn(&settings, parse_library(payload)?, state);
            }
            session = songs(payload, "session")?
                .iter()
                .map(song_to_metadata)
                .collect();
        }
        let service = Rc::clone(&self.service);
        let id = self
            .tasks
            .borrow_mut()
            .spawn(async move { service.run(operation, settings, session, epoch).await });
        Ok(self.step(id))
    }

    fn poll(&self, payload: &Struct) -> MoosyncResult<CustomRequestResponse> {
        let id = text(payload, "task")
            .and_then(|raw| raw.parse().ok())
            .ok_or("Missing or invalid task id")?;
        Ok(self.step(id))
    }

    fn step(&self, id: u64) -> CustomRequestResponse {
        match self.tasks.borrow_mut().step(id, send_requests) {
            Step::Done(output) => result_response(output),
            Step::Pending(id) => response(MIME_PENDING, id.to_string().into_bytes()),
            Step::Unknown => response(MIME_UNKNOWN_TASK, Vec::new()),
        }
    }
}

/// Reads the operation and the user's settings.
fn parse_run(payload: &Struct) -> MoosyncResult<(Operation, Settings)> {
    let string = |key| text(payload, key).unwrap_or_default().to_string();
    let operation = match text(payload, "operation").unwrap_or_default() {
        "list_mixes" => Operation::ListMixes,
        "mix_songs" => Operation::MixSongs {
            playlist_id: string("playlist_id"),
        },
        "explore" => Operation::Explore,
        "autoplay" => Operation::Autoplay {
            queue: songs(payload, "songs")?,
        },
        "smart_playlist" => Operation::SmartPlaylist(SmartPlaylistInput {
            name: string("name"),
            mood: string("mood"),
            languages: string("languages"),
            genres: string("genres"),
            seed_songs: string("seed_songs"),
            seed_song_ids: string_list(payload, "seed_song_ids"),
        }),
        "enrich" => Operation::Enrich {
            songs: songs(payload, "songs")?,
        },
        other => return Err(format!("Unknown operation '{other}'").into()),
    };
    let optional = |key| text(payload, key).map(str::to_string);
    let settings = Settings {
        engine_mode: optional("engine_mode"),
        exploration_percent: optional_number(payload, "exploration_percent"),
        vibe: optional("vibe"),
        language_mode: optional("language_mode"),
        preferred_languages: optional("preferred_languages"),
        preferred_genres: optional("preferred_genres"),
        online_discovery: match kind(payload, "online_discovery") {
            Some(Kind::BoolValue(enabled)) => Some(*enabled),
            _ => None,
        },
        timezone_offset_minutes: optional_number(payload, "timezone_offset_minutes")
            .unwrap_or_default() as i32,
    };
    Ok((operation, settings))
}

fn parse_library_state(payload: &Struct) -> MoosyncResult<LibraryState> {
    Ok(LibraryState {
        plays: number(payload, "play_count")? as u64,
        songs: number(payload, "song_count")? as u64,
        playlist_songs: number(payload, "playlist_song_count")? as u64,
    })
}

fn parse_library(payload: &Struct) -> MoosyncResult<Library> {
    let history: GetListeningHistoryResponse = message(payload, "history")?;
    Ok(Library::new(
        history.entries,
        &songs(payload, "favorites")?,
        &songs(payload, "playlist_songs")?,
        &songs(payload, "library")?,
    ))
}

fn kind<'a>(payload: &'a Struct, key: &str) -> Option<&'a Kind> {
    payload.fields.get(key)?.kind.as_ref()
}

fn text<'a>(payload: &'a Struct, key: &str) -> Option<&'a str> {
    match kind(payload, key)? {
        Kind::StringValue(value) => Some(value),
        _ => None,
    }
}

fn optional_number(payload: &Struct, key: &str) -> Option<f64> {
    match kind(payload, key)? {
        Kind::NumberValue(value) => Some(*value),
        _ => None,
    }
}

fn number(payload: &Struct, key: &str) -> MoosyncResult<f64> {
    Ok(optional_number(payload, key).ok_or_else(|| format!("Missing number '{key}'"))?)
}

fn string_list(payload: &Struct, key: &str) -> Vec<String> {
    let Some(Kind::ListValue(list)) = kind(payload, key) else {
        return Vec::new();
    };
    list.values
        .iter()
        .filter_map(|value| match value.kind.as_ref()? {
            Kind::StringValue(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn message<M: Message + Default>(payload: &Struct, key: &str) -> MoosyncResult<M> {
    let encoded = text(payload, key).ok_or_else(|| format!("Missing '{key}'"))?;
    let bytes = BASE64_STANDARD
        .decode(encoded)
        .map_err(|error| format!("Invalid base64 in '{key}': {error}"))?;
    Ok(M::decode(bytes.as_slice()).map_err(|error| format!("Invalid data in '{key}': {error}"))?)
}

fn songs(payload: &Struct, key: &str) -> MoosyncResult<Vec<Song>> {
    Ok(message::<SearchResult>(payload, key)?.songs)
}

fn response(mime_type: &str, data: Vec<u8>) -> CustomRequestResponse {
    CustomRequestResponse {
        mime_type: Some(mime_type.to_string()),
        data: Some(data),
        redirect_url: None,
    }
}

fn result_response(output: Output) -> CustomRequestResponse {
    let result = SearchResult {
        songs: output.songs,
        playlists: output.playlists,
        ..Default::default()
    };
    response(MIME_RESULT, result.encode_to_vec())
}

/// Sends all requests in parallel. Failed requests and error statuses become
/// `None`, so discovery continues with whatever is available.
fn send_requests(urls: &[String]) -> Vec<Option<Vec<u8>>> {
    let requests: Vec<HttpRequest> = urls
        .iter()
        .map(|url| {
            HttpRequest::get(url.as_str())
                .header("User-Agent", USER_AGENT)
                .timeout_ms(HTTP_TIMEOUT_MS)
        })
        .collect();
    match batch_request_settled(&requests) {
        Ok(results) => results
            .into_iter()
            .map(|result| result.ok().filter(|resp| resp.is_success()))
            .map(|resp| resp.map(|resp| resp.body))
            .collect(),
        Err(error) => {
            warn!("Discovery requests failed: {:?}", error);
            Vec::new()
        }
    }
}

impl Extension for TasteExplorer {}
impl Accounts for TasteExplorer {}
impl ContextMenu for TasteExplorer {}
impl DatabaseEvents for TasteExplorer {}
impl PlayerEvents for TasteExplorer {}
impl PlayerProvider for TasteExplorer {}
impl PreferenceEvents for TasteExplorer {}

impl Provider for TasteExplorer {
    fn custom_request(&self, req: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        let payload = req.payload.unwrap_or_default();
        self.clock.set(number(&payload, "now")? as i64);
        match req.request_id.as_str() {
            REQUEST_RUN => self.run(&payload),
            REQUEST_POLL => self.poll(&payload),
            other => Err(format!("Unknown request '{other}'").into()),
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    if let Err(error) = register_extension(Box::new(TasteExplorer::new())) {
        warn!("Failed to register Taste Explorer: {:?}", error);
    }
}
