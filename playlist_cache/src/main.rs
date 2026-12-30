//! WASM entry point of the Playlist Cache extension.
//!
//! Moosync's core drives it through `custom_request`:
//!
//! | `request_id` | Payload |
//! | --- | --- |
//! | `playlist_cache/start` | `total` (songs in the playlist), `cache_disabled` |
//! | `playlist_cache/resume` | `total`, `result` (`cached`, `ready` or `failed`) and `state` from the last response |
//!
//! The response data is an encoded `Struct` with an optional `message` for the
//! user, the position of the next `song` to cache (missing when done) and the
//! `state` to send back. Nothing is kept here between calls, so a restart of
//! the extension does not interrupt a playlist.

#![no_main]

use std::collections::HashMap;

use moosync_edk::{
    api::{
        Accounts, ContextMenu, DatabaseEvents, Extension, MoosyncResult, PlayerEvents,
        PlayerProvider, PreferenceEvents, Provider, register_extension,
    },
    prost::Message,
    types::{CustomRequest, CustomRequestResponse, Struct, Value, value::Kind},
    warn,
};
use playlist_cache_core::{Progress, SongResult, Step, resume, start};

const REQUEST_START: &str = "playlist_cache/start";
const REQUEST_RESUME: &str = "playlist_cache/resume";
const MIME_STEP: &str = "application/x-protobuf";

struct PlaylistCache;

fn kind<'a>(fields: &'a Struct, key: &str) -> MoosyncResult<&'a Kind> {
    Ok(fields
        .fields
        .get(key)
        .and_then(|value| value.kind.as_ref())
        .ok_or_else(|| format!("Missing '{key}'"))?)
}

fn count(fields: &Struct, key: &str) -> MoosyncResult<usize> {
    match kind(fields, key)? {
        Kind::NumberValue(value) => Ok(*value as usize),
        _ => Err(format!("'{key}' is not a number").into()),
    }
}

fn parse_result(payload: &Struct) -> MoosyncResult<SongResult> {
    match kind(payload, "result")? {
        Kind::StringValue(value) if value == "cached" => Ok(SongResult::Cached),
        Kind::StringValue(value) if value == "ready" => Ok(SongResult::Ready),
        Kind::StringValue(value) if value == "failed" => Ok(SongResult::Failed),
        _ => Err("Unknown song result".into()),
    }
}

fn parse_progress(payload: &Struct) -> MoosyncResult<Progress> {
    let Kind::StructValue(state) = kind(payload, "state")? else {
        return Err("'state' is not a struct".into());
    };
    Ok(Progress {
        cached: count(state, "cached")?,
        ready: count(state, "ready")?,
        failed: count(state, "failed")?,
    })
}

fn fields(entries: Vec<(&str, Kind)>) -> Struct {
    let fields: HashMap<String, Value> = entries
        .into_iter()
        .map(|(key, kind)| (key.to_string(), Value { kind: Some(kind) }))
        .collect();
    Struct { fields }
}

fn response(step: Step) -> CustomRequestResponse {
    let number = |value: usize| Kind::NumberValue(value as f64);
    let state = fields(vec![
        ("cached", number(step.progress.cached)),
        ("ready", number(step.progress.ready)),
        ("failed", number(step.progress.failed)),
    ]);
    let mut entries = vec![("state", Kind::StructValue(state))];
    entries.extend(
        step.message
            .map(|message| ("message", Kind::StringValue(message))),
    );
    entries.extend(step.song.map(|song| ("song", number(song))));
    CustomRequestResponse {
        mime_type: Some(MIME_STEP.to_string()),
        data: Some(fields(entries).encode_to_vec()),
        redirect_url: None,
    }
}

impl Extension for PlaylistCache {}
impl Accounts for PlaylistCache {}
impl ContextMenu for PlaylistCache {}
impl DatabaseEvents for PlaylistCache {}
impl PlayerEvents for PlaylistCache {}
impl PlayerProvider for PlaylistCache {}
impl PreferenceEvents for PlaylistCache {}

impl Provider for PlaylistCache {
    fn custom_request(&self, req: CustomRequest) -> MoosyncResult<CustomRequestResponse> {
        let payload = req.payload.unwrap_or_default();
        let total = count(&payload, "total")?;
        let step = match req.request_id.as_str() {
            REQUEST_START => {
                let is_disabled =
                    matches!(kind(&payload, "cache_disabled")?, Kind::BoolValue(true));
                start(total, is_disabled)
            }
            REQUEST_RESUME => resume(total, parse_progress(&payload)?, parse_result(&payload)?),
            other => return Err(format!("Unknown request '{other}'").into()),
        };
        Ok(response(step))
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn init() {
    if let Err(error) = register_extension(Box::new(PlaylistCache)) {
        warn!("Failed to register Playlist Cache: {:?}", error);
    }
}
