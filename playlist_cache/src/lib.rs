//! Resolves playlist context menu targets and streams playlist songs into
//! Moosync's preload queue page by page.

use std::collections::HashSet;

#[cfg(test)]
mod lib_test;

pub const PACKAGE_NAME: &str = "app.moosync.playlist_cache";
pub const MENU_TITLE: &str = "Download Playlist";

const ACTION_LOCAL_PREFIX: &str = "download_local:";
const ACTION_REMOTE_PREFIX: &str = "download_remote:";
const REMOTE_SEPARATOR: char = '|';
const MAX_REMOTE_PAGES: usize = 500;

/// Identifies whether a playlist context menu action targets a local database
/// playlist or a remote provider extension playlist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaylistTarget {
    Local {
        playlist_id: String,
    },
    Remote {
        provider: String,
        playlist_id: String,
    },
}

/// One page of tracks returned by a remote playlist provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    pub songs: Vec<T>,
    pub next_page_token: Option<String>,
}

/// Encodes a playlist's id and optional provider extension into a context menu
/// `action_id`. Returns `None` when `playlist_id` is blank.
pub fn build_action_id(playlist_id: &str, extension: Option<&str>) -> Option<String> {
    let trimmed_id = playlist_id.trim();
    if trimmed_id.is_empty() {
        return None;
    }
    let provider = extension
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match provider {
        Some(provider) => Some(format!(
            "{ACTION_REMOTE_PREFIX}{provider}{REMOTE_SEPARATOR}{trimmed_id}"
        )),
        None => Some(format!("{ACTION_LOCAL_PREFIX}{trimmed_id}")),
    }
}

/// Parses a context menu `action_id` (with or without host extension prefix)
/// back into a [`PlaylistTarget`].
pub fn parse_action_id(action_id: &str) -> Option<PlaylistTarget> {
    let trimmed = action_id.trim();
    let stripped = trimmed
        .strip_prefix(&format!("extension:{PACKAGE_NAME}:"))
        .or_else(|| trimmed.strip_prefix(&format!("{PACKAGE_NAME}:")))
        .unwrap_or(trimmed);

    if let Some(playlist_id) = stripped.strip_prefix(ACTION_LOCAL_PREFIX) {
        let playlist_id = playlist_id.trim();
        if playlist_id.is_empty() {
            return None;
        }
        return Some(PlaylistTarget::Local {
            playlist_id: playlist_id.to_string(),
        });
    }

    if let Some(rest) = stripped.strip_prefix(ACTION_REMOTE_PREFIX) {
        let (provider, playlist_id) = rest.split_once(REMOTE_SEPARATOR)?;
        let provider = provider.trim();
        let playlist_id = playlist_id.trim();
        if provider.is_empty() || playlist_id.is_empty() {
            return None;
        }
        return Some(PlaylistTarget::Remote {
            provider: provider.to_string(),
            playlist_id: playlist_id.to_string(),
        });
    }

    None
}

/// Fetches songs for `target` and forwards every non-empty batch immediately to
/// `preload_batch`. Returns the total number of songs scheduled.
pub fn preload_playlist<T, E>(
    target: &PlaylistTarget,
    mut fetch_local: impl FnMut(&str) -> Result<Vec<T>, E>,
    mut fetch_remote_page: impl FnMut(&str, &str, Option<&str>) -> Result<Page<T>, E>,
    mut preload_batch: impl FnMut(Vec<T>) -> Result<(), E>,
) -> Result<usize, E> {
    match target {
        PlaylistTarget::Local { playlist_id } => {
            let songs = fetch_local(playlist_id)?;
            let count = songs.len();
            if !songs.is_empty() {
                preload_batch(songs)?;
            }
            Ok(count)
        }
        PlaylistTarget::Remote {
            provider,
            playlist_id,
        } => {
            let mut total = 0usize;
            let mut page_token: Option<String> = None;
            let mut seen_tokens = HashSet::new();

            for _ in 0..MAX_REMOTE_PAGES {
                let page = fetch_remote_page(provider, playlist_id, page_token.as_deref())?;
                if !page.songs.is_empty() {
                    total += page.songs.len();
                    preload_batch(page.songs)?;
                }

                let next = page
                    .next_page_token
                    .map(|token| token.trim().to_string())
                    .filter(|token| !token.is_empty());
                match next {
                    Some(token) if seen_tokens.insert(token.clone()) => {
                        page_token = Some(token);
                    }
                    _ => break,
                }
            }

            Ok(total)
        }
    }
}
