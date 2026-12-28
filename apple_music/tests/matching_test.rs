use matching_lib::{
    CatalogTrackCandidate, EXTENSION_PACKAGE_NAME, build_fallback_search_query,
    clean_title_for_search, extract_own_catalog_id, select_best_fallback_match,
};

#[test]
fn extract_own_catalog_id_accepts_apple_music_ids_and_urls() {
    assert_eq!(
        extract_own_catalog_id(
            Some("app.moosync.apple.music:applemusic:269573364"),
            None,
            None
        ),
        Some("269573364".to_string())
    );
    assert_eq!(
        extract_own_catalog_id(Some("applemusic:269573364"), None, None),
        Some("269573364".to_string())
    );
    assert_eq!(
        extract_own_catalog_id(Some("269573364"), Some(EXTENSION_PACKAGE_NAME), None),
        Some("269573364".to_string())
    );
    assert_eq!(
        extract_own_catalog_id(
            None,
            None,
            Some("https://music.apple.com/us/album/thriller/269572838?i=269573364")
        ),
        Some("269573364".to_string())
    );
    assert_eq!(
        extract_own_catalog_id(
            None,
            Some(""),
            Some("https://beta.music.apple.com/in/song/billie-jean/269573364")
        ),
        Some("269573364".to_string())
    );
}

#[test]
fn extract_own_catalog_id_rejects_foreign_library_and_album_urls() {
    assert_eq!(
        extract_own_catalog_id(
            Some("app.moosync.soundcloud:123456789"),
            Some("app.moosync.soundcloud"),
            Some("https://soundcloud.com/artist/track")
        ),
        None
    );
    assert_eq!(
        extract_own_catalog_id(
            Some("123456789"),
            Some("app.moosync.subsonic"),
            None
        ),
        None
    );
    assert_eq!(
        extract_own_catalog_id(
            Some("spotify:track:5ChkMS8OtdzJeqyybCc9R5"),
            Some("app.moosync.spotify"),
            Some("https://music.apple.com/us/album/thriller/269572838?i=269573364")
        ),
        None
    );
    assert_eq!(
        extract_own_catalog_id(
            Some("applemusic:i.libtrack1"),
            Some(EXTENSION_PACKAGE_NAME),
            None
        ),
        None
    );
    assert_eq!(
        extract_own_catalog_id(
            Some("dQw4w9WgXcQ"),
            Some("app.moosync.youtube.js"),
            None
        ),
        None
    );
    assert_eq!(
        extract_own_catalog_id(None, None, Some("/local/music/song.mp3")),
        None
    );
    assert_eq!(
        extract_own_catalog_id(
            None,
            None,
            Some("https://music.apple.com/us/album/thriller/269572838")
        ),
        None
    );
}

#[test]
fn clean_title_and_build_query_strip_video_noise_and_topic() {
    assert_eq!(
        clean_title_for_search("Billie Jean (Official Music Video) [HD]"),
        "Billie Jean"
    );
    assert_eq!(
        clean_title_for_search("Midnight City (Official Audio)"),
        "Midnight City"
    );
    assert_eq!(build_fallback_search_query(None, &["Michael Jackson"]), None);
    assert_eq!(
        build_fallback_search_query(Some("   "), &["Michael Jackson"]),
        None
    );
    assert_eq!(
        build_fallback_search_query(
            Some("Billie Jean (Official Video)"),
            &["Michael Jackson - Topic"]
        ),
        Some("Billie Jean Michael Jackson".to_string())
    );
    assert_eq!(
        build_fallback_search_query(
            Some("Michael Jackson - Billie Jean (Official Video)"),
            &["Michael Jackson"]
        ),
        Some("Michael Jackson - Billie Jean".to_string())
    );
    assert_eq!(
        build_fallback_search_query(Some("Track Name"), &["Unknown Artist"]),
        Some("Track Name".to_string())
    );
}

#[test]
fn select_best_fallback_match_prefers_exact_over_single_live_long() {
    let candidates = vec![
        CatalogTrackCandidate {
            id: "159293848".to_string(),
            title: "Billie Jean (Single Version)".to_string(),
            artist: "Michael Jackson".to_string(),
            album: Some("The Essential Michael Jackson".to_string()),
            duration_ms: Some(294_601),
        },
        CatalogTrackCandidate {
            id: "655272226".to_string(),
            title: "Billie Jean (Live)".to_string(),
            artist: "Michael Jackson".to_string(),
            album: Some("The Indispensable Collection".to_string()),
            duration_ms: Some(338_920),
        },
        CatalogTrackCandidate {
            id: "273048801".to_string(),
            title: "Billie Jean (Long Version)".to_string(),
            artist: "Michael Jackson".to_string(),
            album: Some("Thriller".to_string()),
            duration_ms: Some(382_867),
        },
        CatalogTrackCandidate {
            id: "269573364".to_string(),
            title: "Billie Jean".to_string(),
            artist: "Michael Jackson".to_string(),
            album: Some("Thriller".to_string()),
            duration_ms: Some(293_802),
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
        Some("269573364".to_string())
    );
}

#[test]
fn select_best_fallback_match_rejects_wrong_artist_and_large_duration_mismatch() {
    let candidates = vec![
        CatalogTrackCandidate {
            id: "wrong_artist".to_string(),
            title: "Billie Jean".to_string(),
            artist: "Tribute Band".to_string(),
            album: Some("Thriller Covers".to_string()),
            duration_ms: Some(294_000),
        },
        CatalogTrackCandidate {
            id: "wrong_duration".to_string(),
            title: "Billie Jean".to_string(),
            artist: "Michael Jackson".to_string(),
            album: Some("Thriller".to_string()),
            duration_ms: Some(450_000),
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
        None
    );
}

#[test]
fn select_best_fallback_match_prefers_matching_album_and_honors_live_query() {
    let album_candidates = vec![
        CatalogTrackCandidate {
            id: "comp_id".to_string(),
            title: "Billie Jean".to_string(),
            artist: "Michael Jackson".to_string(),
            album: Some("Number Ones".to_string()),
            duration_ms: Some(294_000),
        },
        CatalogTrackCandidate {
            id: "thriller_id".to_string(),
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
            &album_candidates
        ),
        Some("thriller_id".to_string())
    );

    let live_candidates = vec![
        CatalogTrackCandidate {
            id: "studio_id".to_string(),
            title: "Billie Jean".to_string(),
            artist: "Michael Jackson".to_string(),
            album: Some("Thriller".to_string()),
            duration_ms: Some(294_000),
        },
        CatalogTrackCandidate {
            id: "live_id".to_string(),
            title: "Billie Jean (Live)".to_string(),
            artist: "Michael Jackson".to_string(),
            album: Some("Live at Wembley".to_string()),
            duration_ms: Some(338_000),
        },
    ];
    assert_eq!(
        select_best_fallback_match(
            "Billie Jean (Live)",
            &["Michael Jackson"],
            None,
            Some(338),
            &live_candidates
        ),
        Some("live_id".to_string())
    );
}
