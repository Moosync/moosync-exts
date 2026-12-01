use std::collections::HashSet;

use recommendations_helper::{
    accept_unique_recommendation, extract_spotify_raw_id, format_song_identity_key,
    history_fingerprint_from_pieces,
};

#[test]
fn test_extract_spotify_raw_id() {
    assert_eq!(
        extract_spotify_raw_id("app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"),
        "4uLU6hMCjMI75M1A2tKUQC"
    );
    assert_eq!(
        extract_spotify_raw_id("spotify:track:4uLU6hMCjMI75M1A2tKUQC"),
        "4uLU6hMCjMI75M1A2tKUQC"
    );
    assert_eq!(
        extract_spotify_raw_id("spotify:artist:0gxyHStUsqpMadRV0Di1Qt"),
        "0gxyHStUsqpMadRV0Di1Qt"
    );
    assert_eq!(
        extract_spotify_raw_id("spotify:album:4C4LvbYS0pxXLW5sGD9EK5"),
        "4C4LvbYS0pxXLW5sGD9EK5"
    );
    assert_eq!(
        extract_spotify_raw_id("spotify:playlist:37i9dQZF1E8UJ1xRHXd2z2"),
        "37i9dQZF1E8UJ1xRHXd2z2"
    );
    assert_eq!(extract_spotify_raw_id("  spotify:abc123  "), "abc123");
    assert_eq!(extract_spotify_raw_id("plain_id"), "plain_id");
}

#[test]
fn test_format_song_identity_key() {
    assert_eq!(
        format_song_identity_key(Some(" Never Gonna Give You Up "), Some(" Rick Astley ")),
        "never gonna give you up|rick astley"
    );
    assert_eq!(format_song_identity_key(None, None), "|");
}

#[test]
fn test_history_fingerprint_deterministic_and_capped_at_15() {
    let base = vec!["s1", "s2", "s3"];
    assert_eq!(
        history_fingerprint_from_pieces(base.iter().copied()),
        history_fingerprint_from_pieces(base.iter().copied())
    );
    assert_ne!(
        history_fingerprint_from_pieces(["s1", "s2"].into_iter()),
        history_fingerprint_from_pieces(["s2", "s1"].into_iter())
    );
    let mut sixteen: Vec<String> = (0..16).map(|i| format!("song_{i}")).collect();
    let fp15 = history_fingerprint_from_pieces(sixteen[..15].iter().map(String::as_str));
    let fp16_a = history_fingerprint_from_pieces(sixteen.iter().map(String::as_str));
    sixteen[15] = "completely_different".to_string();
    let fp16_b = history_fingerprint_from_pieces(sixteen.iter().map(String::as_str));
    assert_eq!(fp15, fp16_a);
    assert_eq!(fp16_a, fp16_b);
}

#[test]
fn test_accept_unique_recommendation_filters_history_dups_and_limit() {
    let mut seen_ids = HashSet::from(["hist1".to_string()]);
    let mut seen_keys = HashSet::from(["existing song|artist a".to_string()]);

    assert!(!accept_unique_recommendation(
        "hist1",
        "new song|artist b",
        &mut seen_ids,
        &mut seen_keys,
        0,
        30
    ));
    assert!(!accept_unique_recommendation(
        "new_id",
        "existing song|artist a",
        &mut seen_ids,
        &mut seen_keys,
        0,
        30
    ));
    assert!(accept_unique_recommendation(
        "rec1",
        "fresh|artist c",
        &mut seen_ids,
        &mut seen_keys,
        0,
        30
    ));
    assert!(!accept_unique_recommendation(
        "rec1",
        "fresh|artist c",
        &mut seen_ids,
        &mut seen_keys,
        1,
        30
    ));
    assert!(!accept_unique_recommendation(
        "rec2",
        "another|artist d",
        &mut seen_ids,
        &mut seen_keys,
        30,
        30
    ));
}
