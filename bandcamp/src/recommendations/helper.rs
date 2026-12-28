//! Pure deduplication helpers for Bandcamp recommendations.

use std::collections::HashSet;

pub fn format_song_identity_key(title: Option<&str>, artist: Option<&str>) -> String {
    let norm_title = title.unwrap_or("").trim().to_lowercase();
    let norm_artist = artist.unwrap_or("").trim().to_lowercase();
    format!("{norm_title}|{norm_artist}")
}

pub fn accept_unique_recommendation(
    raw_id: &str,
    identity_key: &str,
    seen_ids: &mut HashSet<String>,
    seen_keys: &mut HashSet<String>,
    current_len: usize,
    limit: usize,
) -> bool {
    if current_len >= limit {
        return false;
    }
    if !raw_id.is_empty() && seen_ids.contains(raw_id) {
        return false;
    }
    if identity_key != "|" && seen_keys.contains(identity_key) {
        return false;
    }
    if !raw_id.is_empty() {
        seen_ids.insert(raw_id.to_owned());
    }
    if identity_key != "|" {
        seen_keys.insert(identity_key.to_owned());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_rejects_duplicate_id_and_identity_key() {
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();

        assert!(accept_unique_recommendation(
            "t1",
            "song a|artist 1",
            &mut seen_ids,
            &mut seen_keys,
            0,
            2
        ));
        assert!(!accept_unique_recommendation(
            "t1",
            "song b|artist 2",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "t2",
            "song a|artist 1",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(accept_unique_recommendation(
            "t3",
            "song c|artist 3",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "t4",
            "song d|artist 4",
            &mut seen_ids,
            &mut seen_keys,
            2,
            2
        ));
    }
}
