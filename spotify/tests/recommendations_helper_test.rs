use std::collections::HashSet;

use recommendations_helper::{
    accept_unique_recommendation, artist_name_matches, collect_skip_track_ids,
    extract_direct_seed_uri, extract_known_spotify_id, extract_spotify_base62_id,
    extract_spotify_raw_id, format_song_identity_key, has_strong_positive_signal,
    history_fingerprint_from_pieces, history_fingerprint_piece, interleave_lists,
    is_eligible_analytics_seed, normalize_identity_key, resolve_recommendation_limit,
};

#[test]
fn test_extract_spotify_raw_id() {
    assert_eq!(
        extract_spotify_raw_id("app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"),
        "4uLU6hMCjMI75M1A2tKUQC"
    );
    assert_eq!(
        extract_spotify_raw_id("app.moosync.spotify:spotify:artist:0gxyHStUsqpMadRV0Di1Qt"),
        "0gxyHStUsqpMadRV0Di1Qt"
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
fn test_extract_known_spotify_id() {
    assert_eq!(
        extract_known_spotify_id("app.moosync.spotify:0gxyHStUsqpMadRV0Di1Qt"),
        Some("0gxyHStUsqpMadRV0Di1Qt".to_string())
    );
    assert_eq!(
        extract_known_spotify_id("app.moosync.spotify:spotify:artist:0gxyHStUsqpMadRV0Di1Qt"),
        Some("0gxyHStUsqpMadRV0Di1Qt".to_string())
    );
    assert_eq!(
        extract_known_spotify_id("spotify:artist:0gxyHStUsqpMadRV0Di1Qt"),
        Some("0gxyHStUsqpMadRV0Di1Qt".to_string())
    );
    assert_eq!(
        extract_known_spotify_id("0gxyHStUsqpMadRV0Di1Qt"),
        Some("0gxyHStUsqpMadRV0Di1Qt".to_string())
    );
    assert_eq!(
        extract_known_spotify_id("550e8400-e29b-41d4-a716-446655440000"),
        None
    );
    assert_eq!(
        extract_known_spotify_id("app.moosync.youtube:UC12345678901234567890"),
        None
    );
    assert_eq!(extract_known_spotify_id("app.moosync.spotify:"), None);
    assert_eq!(extract_known_spotify_id(""), None);
}

#[test]
fn test_artist_name_matches() {
    assert!(artist_name_matches("Rick Astley", "  rick astley  "));
    assert!(!artist_name_matches("Rick Astley Tribute", "Rick Astley"));
    assert!(!artist_name_matches("", "Rick Astley"));
    assert!(!artist_name_matches("Rick Astley", ""));
}

#[test]
fn test_format_song_identity_key() {
    assert_eq!(
        format_song_identity_key(Some(" Never   Gonna\tGive You Up "), Some(" Rick   Astley ")),
        "never gonna give you up|rick astley"
    );
    assert_eq!(format_song_identity_key(None, None), "|");
}

#[test]
fn test_history_fingerprint_piece_falls_back_from_empty_id() {
    assert_eq!(
        history_fingerprint_piece(Some("  "), Some("  Never Gonna Give You Up ")),
        "Never Gonna Give You Up"
    );
    assert_eq!(
        history_fingerprint_piece(Some(""), Some("Track Title")),
        "Track Title"
    );
    assert_eq!(
        history_fingerprint_piece(Some(" spotify:track:abc "), Some("Track Title")),
        "spotify:track:abc"
    );
    assert_eq!(history_fingerprint_piece(Some("   "), Some("  ")), "");
    assert_eq!(history_fingerprint_piece(None, None), "");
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

#[test]
fn test_resolve_recommendation_limit() {
    assert_eq!(resolve_recommendation_limit(None), 30);
    assert_eq!(resolve_recommendation_limit(Some(0)), 30);
    assert_eq!(resolve_recommendation_limit(Some(12)), 12);
    assert_eq!(resolve_recommendation_limit(Some(250)), 50);
}

#[test]
fn test_extract_direct_seed_uri_rejects_foreign_ids() {
    assert_eq!(
        extract_direct_seed_uri(
            Some("app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"),
            Some("foreign-artist-1")
        ),
        Some("spotify:track:4uLU6hMCjMI75M1A2tKUQC".to_string())
    );
    assert_eq!(
        extract_direct_seed_uri(
            Some("local:song-1"),
            Some("app.moosync.spotify:0gxyHStUsqpMadRV0Di1Qt")
        ),
        Some("spotify:artist:0gxyHStUsqpMadRV0Di1Qt".to_string())
    );
    assert_eq!(
        extract_direct_seed_uri(
            Some("app.moosync.youtube.js:dQw4w9WgXcQ"),
            Some("app.moosync.youtube.js:UCuAXFkgsw1L7xaCfnd5JJOw")
        ),
        None
    );
    assert_eq!(
        extract_direct_seed_uri(
            Some("550e8400-e29b-41d4-a716-446655440000"),
            Some("local-artist-123")
        ),
        None
    );
}

#[test]
fn test_collect_skip_track_ids_filters_to_valid_base62() {
    let excluded = vec![
        "app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC".to_string(),
        "local:not-spotify".to_string(),
        "spotify:track:short".to_string(),
        "spotify:track:0VjIjW4GlUZAMYd2vXMi3b".to_string(),
    ];
    let related = vec![
        "4uLU6hMCjMI75M1A2tKUQC".to_string(),
        "7qiZfU4dY1lWllzX7mPBI3".to_string(),
    ];
    assert_eq!(
        extract_spotify_base62_id("spotify:track:short"),
        None
    );
    assert_eq!(
        collect_skip_track_ids(&excluded, &related, 10),
        vec![
            "4uLU6hMCjMI75M1A2tKUQC".to_string(),
            "0VjIjW4GlUZAMYd2vXMi3b".to_string(),
            "7qiZfU4dY1lWllzX7mPBI3".to_string(),
        ]
    );
    assert_eq!(collect_skip_track_ids(&excluded, &related, 2).len(), 2);
}

#[test]
fn test_normalize_identity_key_and_signals_and_interleave() {
    assert_eq!(
        normalize_identity_key("  Song A | Artist 1 "),
        Some("song a|artist 1".to_string())
    );
    assert_eq!(normalize_identity_key(" | "), None);
    assert_eq!(normalize_identity_key("   "), None);

    assert!(has_strong_positive_signal(1, 0, 0));
    assert!(has_strong_positive_signal(0, 2, 0));
    assert!(has_strong_positive_signal(0, 0, 1));
    assert!(!has_strong_positive_signal(0, 0, 0));

    assert!(is_eligible_analytics_seed(1, 2, 1, 0, 0));
    assert!(!is_eligible_analytics_seed(5, 0, 1, 1, -1));
    assert!(!is_eligible_analytics_seed(2, 3, 0, 0, 0));
    assert!(is_eligible_analytics_seed(3, 1, 0, 0, 0));

    assert_eq!(
        interleave_lists(vec![1, 3, 5], vec![2, 4]),
        vec![1, 2, 3, 4, 5]
    );
}
