//! Pure pagination helpers for TIDAL API endpoints.

pub const DEFAULT_PAGE_SIZE: u32 = 30;

pub fn parse_offset(page_token: Option<&str>) -> u32 {
    page_token
        .and_then(|raw| raw.trim().parse::<u32>().ok())
        .unwrap_or(0)
}

pub fn next_page_token(offset: u32, returned_len: usize, total: usize) -> Option<String> {
    if returned_len == 0 {
        return None;
    }
    let next = offset.saturating_add(returned_len as u32);
    if (next as usize) < total {
        Some(next.to_string())
    } else {
        None
    }
}
