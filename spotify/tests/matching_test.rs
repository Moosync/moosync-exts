use spotify_matching::{
    EXTENSION_PACKAGE_NAME, TrackMatchCandidate, build_fallback_search_query,
    clean_title_for_search, extract_own_track_id, select_best_fallback_match,
};

#[test]
fn extract_own_track_id_accepts_spotify_ids_uris_and_urls() {
    assert_eq!(
        extract_own_track_id(
            Some("app.moosync.spotify:spotify:track:4uLU6hMCjMI75M1A2tKUQC"),
            None,
            None
        ),
        Some("4uLU6hMCjMI75M1A2tKUQC".to_string())
    );
    assert_eq!(
        extract_own_track_id(Some("app.moosync.spotify:4uLU6hMCjMI75M1A2tKUQC"), None, None),
        Some("4uLU6hMCjMI75M1A2tKUQC".to_string())
    );
    assert_eq!(
        extract_own_track_id(Some("spotify:track:4uLU6hMCjMI75M1A2tKUQC"), None, None),
        Some("4uLU6hMCjMI75M1A2tKUQC".to_string())
    );
    assert_eq!(
        extract_own_track_id(
            Some("4uLU6hMCjMI75M1A2tKUQC"),
            Some(EXTENSION_PACKAGE_NAME),
            None
        ),
        Some("4uLU6hMCjMI75M1A2tKUQC".to_string())
    );
    assert_eq!(
        extract_own_track_id(
            None,
            None,
            Some("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?si=abc")
        ),
        Some("4uLU6hMCjMI75M1A2tKUQC".to_string())
    );
    assert_eq!(
        extract_own_track_id(
            None,
            Some(""),
            Some("https://open.spotify.com/intl-en/embed/track/4uLU6hMCjMI75M1A2tKUQC")
        ),
        Some("4uLU6hMCjMI75M1A2tKUQC".to_string())
    );
}

#[test]
fn extract_own_track_id_rejects_foreign_ids_and_non_track_urls() {
    assert_eq!(
        extract_own_track_id(
            Some("app.moosync.tidal:track:92712705"),
            Some("app.moosync.tidal"),
            Some("http://www.tidal.com/track/92712705")
        ),
        None
    );
    assert_eq!(
        extract_own_track_id(
            Some("app.moosync.apple.music:applemusic:269573364"),
            Some("app.moosync.apple.music"),
            Some("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC")
        ),
        None
    );
    assert_eq!(
        extract_own_track_id(
            Some("app.moosync.soundcloud:498655485"),
            Some("app.moosync.soundcloud"),
            None
        ),
        None
    );
    assert_eq!(
        extract_own_track_id(
            None,
            None,
            Some("https://open.spotify.com/album/4uLU6hMCjMI75M1A2tKUQC")
        ),
        None
    );
}

#[test]
fn clean_title_and_build_query_strip_noise_and_topic() {
    assert_eq!(
        clean_title_for_search("Wildfire (Official Music Video) [HD]"),
        "Wildfire"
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
fn select_best_fallback_match_prefers_exact_over_remix_and_live() {
    let candidates = vec![
        TrackMatchCandidate {
            id: "remix123".to_string(),
            title: "Wildfire (Remix)".to_string(),
            artist: "Fairlane, Nevve".to_string(),
            album: Some("Wildfire".to_string()),
            duration_ms: Some(217_000),
        },
        TrackMatchCandidate {
            id: "live123".to_string(),
            title: "Wildfire (Live)".to_string(),
            artist: "Fairlane, Nevve".to_string(),
            album: Some("Live".to_string()),
            duration_ms: Some(217_000),
        },
        TrackMatchCandidate {
            id: "exact123".to_string(),
            title: "Wildfire".to_string(),
            artist: "Fairlane, Nevve".to_string(),
            album: Some("Wildfire".to_string()),
            duration_ms: Some(217_100),
        },
    ];

    assert_eq!(
        select_best_fallback_match(
            "Wildfire",
            &["Fairlane", "Nevve"],
            Some("Wildfire"),
            Some(217),
            &candidates
        ),
        Some("exact123".to_string())
    );
}

#[test]
fn select_best_fallback_match_rejects_wrong_artist_and_duration_mismatch() {
    let candidates = vec![
        TrackMatchCandidate {
            id: "wrongartist".to_string(),
            title: "Wildfire".to_string(),
            artist: "Tribute Band".to_string(),
            album: Some("Wildfire".to_string()),
            duration_ms: Some(217_000),
        },
        TrackMatchCandidate {
            id: "wrongduration".to_string(),
            title: "Wildfire".to_string(),
            artist: "Fairlane".to_string(),
            album: Some("Wildfire".to_string()),
            duration_ms: Some(400_000),
        },
    ];

    assert_eq!(
        select_best_fallback_match("Wildfire", &["Fairlane"], Some("Wildfire"), Some(217), &candidates),
        None
    );
}

#[test]
fn select_best_fallback_match_prefers_matching_album() {
    let candidates = vec![
        TrackMatchCandidate {
            id: "comp123".to_string(),
            title: "Billie Jean".to_string(),
            artist: "Michael Jackson".to_string(),
            album: Some("Number Ones".to_string()),
            duration_ms: Some(294_000),
        },
        TrackMatchCandidate {
            id: "thriller123".to_string(),
            title: "Billie Jean".to_string(),
            artist: "Michael Jackson".to_string(),
            album: Some("Thriller".to_string()),
            duration_ms: Some(294_000),
        },
    ];

    assert_eq!(
        select_best_fallback_match(
            "Billie Jean",
            &["Michael Jackson"],
            Some("Thriller"),
            Some(294),
            &candidates
        ),
        Some("thriller123".to_string())
    );
}
