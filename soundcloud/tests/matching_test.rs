use soundcloud_matching::{
    EXTENSION_PACKAGE_NAME, TrackMatchCandidate, build_fallback_search_query,
    clean_title_for_search, extract_own_track_id, rank_fallback_matches,
};

#[test]
fn extract_own_track_id_accepts_soundcloud_ids() {
    assert_eq!(
        extract_own_track_id(Some("app.moosync.soundcloud:498655485"), None),
        Some(498655485)
    );
    assert_eq!(
        extract_own_track_id(Some("498655485"), Some(EXTENSION_PACKAGE_NAME)),
        Some(498655485)
    );
    assert_eq!(
        extract_own_track_id(Some("  app.moosync.soundcloud: 12345  "), None),
        Some(12345)
    );
}

#[test]
fn extract_own_track_id_rejects_foreign_and_malformed_ids() {
    assert_eq!(
        extract_own_track_id(
            Some("app.moosync.tidal:track:92712705"),
            Some("app.moosync.tidal")
        ),
        None
    );
    assert_eq!(
        extract_own_track_id(
            Some("app.moosync.spotify:spotify:track:4uLU6hMCjMI75M1A2tKUQC"),
            Some("app.moosync.spotify")
        ),
        None
    );
    assert_eq!(
        extract_own_track_id(
            Some("app.moosync.apple.music:applemusic:269573364"),
            Some("app.moosync.apple.music")
        ),
        None
    );
    assert_eq!(
        extract_own_track_id(Some("app.moosync.soundcloud:not-a-number"), None),
        None
    );
    assert_eq!(extract_own_track_id(Some("498655485"), None), None);
    assert_eq!(extract_own_track_id(None, Some(EXTENSION_PACKAGE_NAME)), None);
}

#[test]
fn clean_title_and_build_query_strip_noise_and_topic() {
    assert_eq!(
        clean_title_for_search("Wildfire (Official Audio) [HD]"),
        "Wildfire"
    );
    assert_eq!(
        clean_title_for_search("Midnight City [Official Video]"),
        "Midnight City"
    );
    assert_eq!(build_fallback_search_query(None, &["Fairlane"]), None);
    assert_eq!(build_fallback_search_query(Some("   "), &["Fairlane"]), None);
    assert_eq!(
        build_fallback_search_query(
            Some("Wildfire (Official Audio)"),
            &["Fairlane - Topic", "Nevve"]
        ),
        Some("Wildfire Fairlane".to_string())
    );
    assert_eq!(
        build_fallback_search_query(Some("Fairlane - Wildfire (Official Video)"), &["Fairlane"]),
        Some("Fairlane - Wildfire".to_string())
    );
    assert_eq!(
        build_fallback_search_query(Some("Wildfire"), &["Unknown Artist"]),
        Some("Wildfire".to_string())
    );
}

#[test]
fn select_best_fallback_match_prefers_exact_and_handles_artist_title_format() {
    let candidates = vec![
        TrackMatchCandidate {
            id: 1,
            title: "Wildfire (Remix)".to_string(),
            artist: "Fairlane".to_string(),
            duration_ms: Some(217_000),
        },
        TrackMatchCandidate {
            id: 2,
            title: "Wildfire (Karaoke Version)".to_string(),
            artist: "Fairlane".to_string(),
            duration_ms: Some(217_000),
        },
        TrackMatchCandidate {
            id: 3,
            title: "Fairlane - Wildfire (ft. Nevve)".to_string(),
            artist: "Proximity".to_string(),
            duration_ms: Some(217_000),
        },
        TrackMatchCandidate {
            id: 4,
            title: "Wildfire".to_string(),
            artist: "Fairlane".to_string(),
            duration_ms: Some(217_000),
        },
    ];

    let ranked = rank_fallback_matches("Wildfire", &["Fairlane", "Nevve"], Some(217), &candidates);
    assert_eq!(&ranked[..2], &[4, 3]);
    assert_eq!(ranked.first().copied(), Some(4));
}

#[test]
fn select_best_fallback_match_accepts_label_repost_with_artist_in_title() {
    let candidates = vec![
        TrackMatchCandidate {
            id: 10,
            title: "Wildfire (Sped Up)".to_string(),
            artist: "Random User".to_string(),
            duration_ms: Some(180_000),
        },
        TrackMatchCandidate {
            id: 11,
            title: "Fairlane - Wildfire".to_string(),
            artist: "Trap Nation".to_string(),
            duration_ms: Some(217_000),
        },
    ];

    assert_eq!(
        rank_fallback_matches("Wildfire", &["Fairlane"], Some(217), &candidates)
            .into_iter()
            .next(),
        Some(11)
    );
}

#[test]
fn select_best_fallback_match_rejects_wrong_artist_and_duration_mismatch() {
    let candidates = vec![
        TrackMatchCandidate {
            id: 20,
            title: "Wildfire".to_string(),
            artist: "Completely Different Artist".to_string(),
            duration_ms: Some(217_000),
        },
        TrackMatchCandidate {
            id: 21,
            title: "Wildfire".to_string(),
            artist: "Fairlane".to_string(),
            duration_ms: Some(400_000),
        },
    ];

    assert_eq!(
        rank_fallback_matches("Wildfire", &["Fairlane"], Some(217), &candidates),
        Vec::<i64>::new()
    );
}
