use std::fmt;

use moosync_edk::MoosyncError;

#[derive(Debug)]
pub enum OfficialApiError {
    NotAuthenticated,
    Client(String),
    OAuth(String),
    NotFound(String),
}

impl fmt::Display for OfficialApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAuthenticated => write!(f, "Official Spotify API: not authenticated"),
            Self::Client(msg) => write!(f, "Official Spotify API error: {msg}"),
            Self::OAuth(msg) => write!(f, "Official Spotify OAuth error: {msg}"),
            Self::NotFound(msg) => write!(f, "Official Spotify API not found: {msg}"),
        }
    }
}

impl std::error::Error for OfficialApiError {}

impl From<rspotify::ClientError> for OfficialApiError {
    fn from(err: rspotify::ClientError) -> Self {
        Self::Client(err.to_string())
    }
}

impl From<String> for OfficialApiError {
    fn from(err: String) -> Self {
        Self::Client(err)
    }
}

impl From<&str> for OfficialApiError {
    fn from(err: &str) -> Self {
        Self::Client(err.to_string())
    }
}

impl From<OfficialApiError> for MoosyncError {
    fn from(err: OfficialApiError) -> Self {
        MoosyncError::from(err.to_string())
    }
}

#[derive(Debug)]
pub enum SpotApiError {
    Http(String),
    Unauthorized,
    Decode(String),
    BundleParse(String),
    MissingHash(&'static str),
    NotFound(&'static str),
    Totp(String),
}

impl fmt::Display for SpotApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(msg) => write!(f, "SpotApi HTTP error: {msg}"),
            Self::Unauthorized => write!(f, "SpotApi unauthorized"),
            Self::Decode(msg) => write!(f, "SpotApi decode error: {msg}"),
            Self::BundleParse(msg) => write!(f, "SpotApi bundle parse error: {msg}"),
            Self::MissingHash(op) => write!(f, "SpotApi missing query hash for {op}"),
            Self::NotFound(resource) => write!(f, "SpotApi {resource} not found"),
            Self::Totp(msg) => write!(f, "SpotApi TOTP error: {msg}"),
        }
    }
}

impl std::error::Error for SpotApiError {}

impl From<reqwest::Error> for SpotApiError {
    fn from(err: reqwest::Error) -> Self {
        Self::Http(err.to_string())
    }
}

impl From<SpotApiError> for MoosyncError {
    fn from(err: SpotApiError) -> Self {
        MoosyncError::from(err.to_string())
    }
}
