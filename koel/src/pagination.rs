use serde::Deserialize;

pub const KOEL_SLICE_PAGE_SIZE: usize = 100;

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PaginationLinks {
    pub next: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PaginationMeta {
    pub current_page: Option<u64>,
    pub last_page: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PaginatedEnvelope<T> {
    pub data: Vec<T>,
    pub links: Option<PaginationLinks>,
    pub meta: Option<PaginationMeta>,
}

impl<T> PaginatedEnvelope<T> {
    pub fn has_more(&self) -> bool {
        if let Some(meta) = &self.meta
            && let (Some(current_page), Some(last_page)) = (meta.current_page, meta.last_page)
        {
            return current_page < last_page;
        }
        if let Some(links) = &self.links {
            return links
                .next
                .as_deref()
                .is_some_and(|next| !next.trim().is_empty());
        }
        !self.data.is_empty()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum SongListResponse<T> {
    Paginated(PaginatedEnvelope<T>),
    Flat(Vec<T>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KoelPageToken {
    First,
    ServerPage(u64),
    Offset(usize),
}

pub fn parse_koel_page_token(token: Option<&str>) -> KoelPageToken {
    let Some(trimmed) = token.map(str::trim).filter(|t| !t.is_empty()) else {
        return KoelPageToken::First;
    };
    if let Some(raw_offset) = trimmed.strip_prefix("offset:") {
        return raw_offset
            .trim()
            .parse::<usize>()
            .map(KoelPageToken::Offset)
            .unwrap_or(KoelPageToken::First);
    }
    if let Some(raw_page) = trimmed.strip_prefix("page:") {
        return raw_page
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|page| *page >= 1)
            .map(KoelPageToken::ServerPage)
            .unwrap_or(KoelPageToken::First);
    }
    trimmed
        .parse::<u64>()
        .ok()
        .filter(|page| *page >= 1)
        .map(KoelPageToken::ServerPage)
        .unwrap_or(KoelPageToken::First)
}

pub fn paginate_flat_songs<T>(
    mut items: Vec<T>,
    offset: usize,
    page_size: usize,
) -> (Vec<T>, Option<String>) {
    let total = items.len();
    if page_size == 0 || offset >= total {
        return (Vec::new(), None);
    }
    let end = (offset + page_size).min(total);
    let page: Vec<T> = items.drain(offset..end).collect();
    let next_token = (end < total).then(|| format!("offset:{end}"));
    (page, next_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_page_token_variants() {
        assert_eq!(parse_koel_page_token(None), KoelPageToken::First);
        assert_eq!(parse_koel_page_token(Some("")), KoelPageToken::First);
        assert_eq!(parse_koel_page_token(Some("   ")), KoelPageToken::First);
        assert_eq!(parse_koel_page_token(Some("0")), KoelPageToken::First);
        assert_eq!(parse_koel_page_token(Some("page:0")), KoelPageToken::First);
        assert_eq!(parse_koel_page_token(Some("invalid")), KoelPageToken::First);
        assert_eq!(
            parse_koel_page_token(Some("2")),
            KoelPageToken::ServerPage(2)
        );
        assert_eq!(
            parse_koel_page_token(Some("page:3")),
            KoelPageToken::ServerPage(3)
        );
        assert_eq!(
            parse_koel_page_token(Some("offset:100")),
            KoelPageToken::Offset(100)
        );
    }

    #[test]
    fn paginate_flat_songs_slices_and_emits_offset_token() {
        let items: Vec<usize> = (0..5).collect();
        let (p1, t1) = paginate_flat_songs(items.clone(), 0, 2);
        assert_eq!(p1, vec![0, 1]);
        assert_eq!(t1.as_deref(), Some("offset:2"));

        let (p2, t2) = paginate_flat_songs(items.clone(), 2, 2);
        assert_eq!(p2, vec![2, 3]);
        assert_eq!(t2.as_deref(), Some("offset:4"));

        let (p3, t3) = paginate_flat_songs(items.clone(), 4, 2);
        assert_eq!(p3, vec![4]);
        assert_eq!(t3, None);

        let (exact, t_exact) = paginate_flat_songs(vec![1, 2], 0, 2);
        assert_eq!(exact, vec![1, 2]);
        assert_eq!(t_exact, None);

        let (oob, t_oob) = paginate_flat_songs(items, 5, 2);
        assert!(oob.is_empty());
        assert_eq!(t_oob, None);
    }

    #[test]
    fn paginated_envelope_has_more_prefers_meta_then_links() {
        let with_meta_more: PaginatedEnvelope<u32> = PaginatedEnvelope {
            data: vec![1],
            links: None,
            meta: Some(PaginationMeta {
                current_page: Some(1),
                last_page: Some(3),
            }),
        };
        assert!(with_meta_more.has_more());

        let with_meta_last: PaginatedEnvelope<u32> = PaginatedEnvelope {
            data: vec![1],
            links: Some(PaginationLinks {
                next: Some("http://localhost/api/songs?page=2".into()),
            }),
            meta: Some(PaginationMeta {
                current_page: Some(2),
                last_page: Some(2),
            }),
        };
        assert!(!with_meta_last.has_more());

        let with_links_more: PaginatedEnvelope<u32> = PaginatedEnvelope {
            data: vec![1],
            links: Some(PaginationLinks {
                next: Some("http://localhost/api/songs?page=2".into()),
            }),
            meta: None,
        };
        assert!(with_links_more.has_more());

        let with_links_none: PaginatedEnvelope<u32> = PaginatedEnvelope {
            data: vec![1],
            links: Some(PaginationLinks { next: None }),
            meta: None,
        };
        assert!(!with_links_none.has_more());

        let no_meta_or_links: PaginatedEnvelope<u32> = PaginatedEnvelope {
            data: vec![1],
            links: None,
            meta: None,
        };
        assert!(no_meta_or_links.has_more());

        let empty_no_meta: PaginatedEnvelope<u32> = PaginatedEnvelope {
            data: vec![],
            links: None,
            meta: None,
        };
        assert!(!empty_no_meta.has_more());
    }

    #[test]
    fn song_list_response_deserializes_flat_and_paginated() {
        let flat: SongListResponse<u32> = serde_json::from_str("[1, 2, 3]").unwrap();
        assert!(matches!(flat, SongListResponse::Flat(ref v) if v == &[1, 2, 3]));

        let paginated: SongListResponse<u32> = serde_json::from_str(
            r#"{"data":[10,20],"links":{"next":"http://x/?page=2"},"meta":{"current_page":1,"last_page":2}}"#,
        )
        .unwrap();
        match paginated {
            SongListResponse::Paginated(env) => {
                assert_eq!(env.data, vec![10, 20]);
                assert!(env.has_more());
            }
            SongListResponse::Flat(_) => panic!("expected paginated response"),
        }
    }
}
