use moosync_edk::MoosyncError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pagination {
    pub limit: u32,
    pub offset: u32,
    pub token: Option<String>,
    pub is_first: bool,
    pub is_valid: bool,
}

impl Default for Pagination {
    fn default() -> Self {
        Self {
            limit: 50,
            offset: 0,
            token: None,
            is_first: false,
            is_valid: false,
        }
    }
}

impl Pagination {
    pub fn next_page(&self) -> Self {
        Self {
            limit: self.limit,
            offset: self.offset + self.limit.max(1),
            token: self.token.clone(),
            is_first: false,
            is_valid: true,
        }
    }

    pub fn next_page_wtoken(&self, token: Option<String>) -> Self {
        Self {
            limit: self.limit,
            offset: self.offset + self.limit,
            token,
            is_first: false,
            is_valid: true,
        }
    }
}

impl TryFrom<Pagination> for String {
    type Error = MoosyncError;

    fn try_from(value: Pagination) -> Result<Self, Self::Error> {
        serde_json::to_string(&value).map_err(|e| MoosyncError::String(e.to_string()))
    }
}

pub fn parse_next_page_token(token_raw: Option<String>) -> Pagination {
    token_raw
        .map(|token| serde_json::from_str(&token).unwrap_or_default())
        .unwrap_or_default()
}
