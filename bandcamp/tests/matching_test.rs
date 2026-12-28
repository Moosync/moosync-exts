use matching_lib::{
    AlbumRef, MatchCandidate, TrackRef, format_album_id, format_artist_id, format_track_id,
    parse_album_id, parse_artist_id, parse_track_id, select_best_match,
};

#[test]
fn test_id_roundtrip() {
    let track_id = format_track_id(101, 'a', 202, 303);
    let album_id = format_album_id(101, 202);
    let artist_id = format_artist_id(101);

    assert_eq!(
        parse_track_id(&format!("app.moosync.bandcamp:{track_id}")),
        Some(TrackRef {
            band_id: 101,
            tralbum_type: 'a',
            tralbum_id: 202,
            track_id: 303,
        })
    );
    assert_eq!(
        parse_album_id(&album_id),
        Some(AlbumRef {
            band_id: 101,
            album_id: 202,
        })
    );
    assert_eq!(parse_artist_id(&artist_id), Some(101));
}

#[test]
fn test_select_best_match() {
    let candidates = vec![
        MatchCandidate {
            id: "wrong".to_string(),
            title: "Other Song".to_string(),
            artist: "Wrong Artist".to_string(),
        },
        MatchCandidate {
            id: "exact".to_string(),
            title: "Daydream".to_string(),
            artist: "Tycho".to_string(),
        },
    ];

    let best = select_best_match("Daydream", "Tycho", &candidates);

    assert_eq!(best.as_deref(), Some("exact"));
}
