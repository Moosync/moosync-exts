use matching_lib::{
    MatchCandidate, PACKAGE_NAME, format_album_id, format_artist_id, format_playlist_id,
    format_track_id, parse_album_id, parse_artist_id, parse_native_track_id, parse_playlist_id,
    parse_track_id, select_best_match,
};

#[test]
fn test_id_roundtrip() {
    assert_eq!(parse_track_id(&format_track_id(42)), Some(42));
    assert_eq!(
        parse_track_id("app.moosync.tidal:track:42"),
        Some(42)
    );
    assert_eq!(parse_album_id(&format_album_id(77)), Some(77));
    assert_eq!(parse_artist_id(&format_artist_id(99)), Some(99));
    assert_eq!(
        parse_playlist_id(&format_playlist_id("abc-def")),
        Some("abc-def")
    );
}

#[test]
fn test_parse_native_track_id_rejects_foreign_numeric_ids() {
    assert_eq!(
        parse_native_track_id("app.moosync.tidal:track:1550546", None),
        Some(1550546)
    );
    assert_eq!(
        parse_native_track_id("1550546", Some(PACKAGE_NAME)),
        Some(1550546)
    );
    assert_eq!(
        parse_native_track_id("1440857781", Some("app.moosync.apple_music")),
        None
    );
    assert_eq!(
        parse_native_track_id("track:1440857781", Some("app.moosync.soundcloud")),
        None
    );
    assert_eq!(parse_native_track_id("1440857781", None), None);
}

#[test]
fn test_select_best_match() {
    let candidates = vec![
        MatchCandidate {
            id: 1,
            title: "Digital Love".to_string(),
            artist: "Wrong Artist".to_string(),
            duration_secs: Some(301),
        },
        MatchCandidate {
            id: 2,
            title: "Digital Love".to_string(),
            artist: "Daft Punk".to_string(),
            duration_secs: Some(301),
        },
        MatchCandidate {
            id: 3,
            title: "Digital Love".to_string(),
            artist: "Daft Punk".to_string(),
            duration_secs: Some(120),
        },
    ];

    assert_eq!(
        select_best_match("Digital Love", "Daft Punk", Some(301), &candidates),
        Some(2)
    );
}
