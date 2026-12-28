use std::fmt;

use moosync_edk::MoosyncError;

/// Custom error type for the Koel extension.
#[derive(Debug, Clone)]
pub enum KoelError {
    Json(String),
    MissingToken,
    PlaylistError,
    PlaylistContentError,
    SearchFailure,
    Other(String),
}

impl fmt::Display for KoelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KoelError::Json(e) => write!(f, "JSON error: {e}"),
            KoelError::Other(e) => write!(f, "Other error: {e}"),
            KoelError::MissingToken => write!(f, "Missing auth token"),
            KoelError::PlaylistError => write!(f, "Could not fetch playlists"),
            KoelError::PlaylistContentError => write!(f, "Could not fetch playlist content"),
            KoelError::SearchFailure => write!(f, "Failed to search"),
        }
    }
}

impl std::error::Error for KoelError {}

impl From<KoelError> for MoosyncError {
    fn from(err: KoelError) -> Self {
        MoosyncError::String(err.to_string())
    }
}

impl From<serde_json::Error> for KoelError {
    fn from(e: serde_json::Error) -> Self {
        KoelError::Json(e.to_string())
    }
}

impl From<MoosyncError> for KoelError {
    fn from(e: MoosyncError) -> Self {
        KoelError::Other(e.to_string())
    }
}
