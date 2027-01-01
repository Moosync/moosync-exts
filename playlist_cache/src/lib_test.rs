use crate::{Page, PlaylistTarget, build_action_id, parse_action_id, preload_playlist};

#[test]
fn test_action_id_roundtrip_local() {
    let action_id = build_action_id("local-playlist-1", None).unwrap();

    let parsed = parse_action_id(&action_id);

    assert_eq!(
        parsed,
        Some(PlaylistTarget::Local {
            playlist_id: "local-playlist-1".to_string(),
        })
    );
}

#[test]
fn test_action_id_roundtrip_remote_with_colons_and_host_prefix() {
    let action_id = build_action_id(
        "app.moosync.spotify:playlist:abc123",
        Some("app.moosync.spotify"),
    )
    .unwrap();
    let host_prefixed = format!("extension:app.moosync.playlist_cache:{action_id}");

    let parsed = parse_action_id(&host_prefixed);

    assert_eq!(
        parsed,
        Some(PlaylistTarget::Remote {
            provider: "app.moosync.spotify".to_string(),
            playlist_id: "app.moosync.spotify:playlist:abc123".to_string(),
        })
    );
}

#[test]
fn test_build_action_id_rejects_blank_playlist_id() {
    assert_eq!(build_action_id("   ", None), None);
    assert_eq!(build_action_id("", Some("app.moosync.youtube.js")), None);
}

#[test]
fn test_parse_action_id_rejects_malformed_values() {
    assert_eq!(parse_action_id("unknown:123"), None);
    assert_eq!(parse_action_id("download_local:"), None);
    assert_eq!(parse_action_id("download_remote:provider_only"), None);
    assert_eq!(parse_action_id("download_remote:|id"), None);
    assert_eq!(parse_action_id("download_remote:provider|"), None);
}

#[test]
fn test_preload_local_playlist_sends_single_batch() {
    let target = PlaylistTarget::Local {
        playlist_id: "pl-1".to_string(),
    };
    let mut batches: Vec<Vec<String>> = Vec::new();

    let count = preload_playlist(
        &target,
        |id| {
            assert_eq!(id, "pl-1");
            Ok::<_, String>(vec!["s1".to_string(), "s2".to_string()])
        },
        |_, _, _| panic!("remote fetch should not run for local playlists"),
        |songs| {
            batches.push(songs);
            Ok(())
        },
    )
    .unwrap();

    assert_eq!(count, 2);
    assert_eq!(batches, vec![vec!["s1".to_string(), "s2".to_string()]]);
}

#[test]
fn test_preload_empty_local_playlist_skips_preload_call() {
    let target = PlaylistTarget::Local {
        playlist_id: "empty".to_string(),
    };
    let mut called = false;

    let count = preload_playlist(
        &target,
        |_| Ok::<Vec<String>, String>(Vec::new()),
        |_, _, _| panic!("remote fetch should not run"),
        |_| {
            called = true;
            Ok(())
        },
    )
    .unwrap();

    assert_eq!(count, 0);
    assert!(!called);
}

#[test]
fn test_preload_remote_playlist_calls_preload_per_page() {
    let target = PlaylistTarget::Remote {
        provider: "app.moosync.youtube.js".to_string(),
        playlist_id: "PL123".to_string(),
    };
    let mut tokens_seen = Vec::new();
    let mut batches: Vec<Vec<&str>> = Vec::new();

    let count = preload_playlist(
        &target,
        |_| panic!("local fetch should not run for remote playlists"),
        |provider, playlist_id, page_token| {
            assert_eq!(provider, "app.moosync.youtube.js");
            assert_eq!(playlist_id, "PL123");
            tokens_seen.push(page_token.map(str::to_string));
            let page = match page_token {
                None => Page {
                    songs: vec!["s1", "s2"],
                    next_page_token: Some("page-2".to_string()),
                },
                Some("page-2") => Page {
                    songs: vec![],
                    next_page_token: Some("page-3".to_string()),
                },
                Some("page-3") => Page {
                    songs: vec!["s3"],
                    next_page_token: None,
                },
                other => panic!("unexpected token: {other:?}"),
            };
            Ok::<_, String>(page)
        },
        |songs| {
            batches.push(songs);
            Ok(())
        },
    )
    .unwrap();

    assert_eq!(count, 3);
    assert_eq!(
        tokens_seen,
        vec![None, Some("page-2".to_string()), Some("page-3".to_string())]
    );
    assert_eq!(batches, vec![vec!["s1", "s2"], vec!["s3"]]);
}

#[test]
fn test_preload_remote_playlist_stops_on_repeated_page_token() {
    let target = PlaylistTarget::Remote {
        provider: "ext".to_string(),
        playlist_id: "pl".to_string(),
    };
    let mut calls = 0usize;
    let mut batches = Vec::new();

    let count = preload_playlist(
        &target,
        |_| panic!("local fetch should not run"),
        |_, _, _| {
            calls += 1;
            Ok::<_, String>(Page {
                songs: vec![calls],
                next_page_token: Some("same-token".to_string()),
            })
        },
        |songs| {
            batches.push(songs);
            Ok(())
        },
    )
    .unwrap();

    assert_eq!(calls, 2);
    assert_eq!(count, 2);
    assert_eq!(batches, vec![vec![1], vec![2]]);
}
