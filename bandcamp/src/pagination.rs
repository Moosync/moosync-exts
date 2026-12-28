//! Pure pagination helpers for Bandcamp lists.

pub const DEFAULT_PAGE_SIZE: usize = 30;

/// Slices `items` according to an optional numeric offset token.
pub fn paginate_slice<T>(
    items: Vec<T>,
    page_token: Option<&str>,
    page_size: usize,
) -> (Vec<T>, Option<String>) {
    let limit = page_size.max(1);
    let offset = page_token
        .and_then(|raw| raw.trim().parse::<usize>().ok())
        .unwrap_or(0);
    if offset >= items.len() {
        return (Vec::new(), None);
    }
    let end = (offset + limit).min(items.len());
    let next_token = if end < items.len() {
        Some(end.to_string())
    } else {
        None
    };
    let page = items.into_iter().skip(offset).take(limit).collect();
    (page, next_token)
}
