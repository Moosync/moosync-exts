//! Pure deduplication and fingerprinting helpers for recommendations.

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
    if !raw_id.is_empty() && !seen_ids.insert(raw_id.to_owned()) {
        return false;
    }
    if identity_key != "|" && !seen_keys.insert(identity_key.to_owned()) {
        return false;
    }
    true
}

pub fn history_fingerprint_from_pieces<'a>(pieces: impl Iterator<Item = &'a str>) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for piece in pieces {
        for byte in piece.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash ^= u64::from(b'|');
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_rejects_duplicate_id_and_identity_key() {
        let mut seen_ids = HashSet::new();
        let mut seen_keys = HashSet::new();

        assert!(accept_unique_recommendation(
            "id-1",
            "song a|artist 1",
            &mut seen_ids,
            &mut seen_keys,
            0,
            2
        ));
        assert!(!accept_unique_recommendation(
            "id-1",
            "song b|artist 2",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "id-2",
            "song a|artist 1",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(accept_unique_recommendation(
            "id-3",
            "song c|artist 3",
            &mut seen_ids,
            &mut seen_keys,
            1,
            2
        ));
        assert!(!accept_unique_recommendation(
            "id-4",
            "song d|artist 4",
            &mut seen_ids,
            &mut seen_keys,
            2,
            2
        ));
    }

    #[test]
    fn fingerprint_is_stable_and_sensitive_to_content() {
        let a = history_fingerprint_from_pieces(["s1", "s2"].into_iter());
        let b = history_fingerprint_from_pieces(["s1", "s2"].into_iter());
        let c = history_fingerprint_from_pieces(["s1", "s3"].into_iter());
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
