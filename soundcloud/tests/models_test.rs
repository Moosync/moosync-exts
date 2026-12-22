use soundcloud_models::{
    ScMedia, ScTrack, ScTranscoding, ScTranscodingFormat, ScUser, append_query_params,
    effective_duration_ms, extract_asset_urls, extract_client_id, is_blocked_track,
    is_playable_in_search, is_snipped_track, parse_sc_id, resolve_artist_name,
    select_playable_transcoding, upgrade_artwork_url,
};

fn make_transcoding(protocol: &str, mime_type: &str, preset: &str, snipped: bool) -> ScTranscoding {
    ScTranscoding {
        url: format!("https://api-v2.soundcloud.com/media/{protocol}/{preset}"),
        preset: preset.to_string(),
        snipped,
        format: ScTranscodingFormat {
            protocol: protocol.to_string(),
            mime_type: mime_type.to_string(),
        },
    }
}

fn make_track(policy: &str, duration: u64, full_duration: u64, transcodings: Vec<ScTranscoding>) -> ScTrack {
    ScTrack {
        id: 123,
        title: "Track".to_string(),
        duration,
        full_duration,
        policy: policy.to_string(),
        media: ScMedia { transcodings },
        ..Default::default()
    }
}

#[test]
fn test_resolve_artist_name_priority() {
    let with_username = ScUser {
        username: " Daft Punk ".to_string(),
        full_name: "DP Full".to_string(),
        first_name: "Thomas".to_string(),
        last_name: "Bangalter".to_string(),
        ..Default::default()
    };
    let with_full_name = ScUser {
        full_name: " Guy-Manuel ".to_string(),
        first_name: "Guy".to_string(),
        last_name: "Manuel".to_string(),
        ..Default::default()
    };
    let with_first_last = ScUser {
        first_name: " Flume ".to_string(),
        last_name: " Harley ".to_string(),
        ..Default::default()
    };
    let empty = ScUser::default();

    assert_eq!(resolve_artist_name(&with_username).as_deref(), Some("Daft Punk"));
    assert_eq!(resolve_artist_name(&with_full_name).as_deref(), Some("Guy-Manuel"));
    assert_eq!(resolve_artist_name(&with_first_last).as_deref(), Some("Flume Harley"));
    assert_eq!(resolve_artist_name(&empty), None);
}

#[test]
fn test_policy_and_search_filtering() {
    let full_track = make_track(
        "ALLOW",
        158_087,
        158_107,
        vec![make_transcoding("hls", "audio/mp4; codecs=\"mp4a.40.2\"", "aac_96k", false)],
    );
    let snip_policy_track = make_track(
        "SNIP",
        30_000,
        429_584,
        vec![make_transcoding("progressive", "audio/mpeg", "mp3_1_0", true)],
    );
    let snip_transcoding_track = make_track(
        "ALLOW",
        30_000,
        200_000,
        vec![make_transcoding("hls", "audio/mpeg", "mp3_1_0", true)],
    );
    let blocked_track = make_track(
        "BLOCK",
        320_357,
        320_357,
        vec![make_transcoding("hls", "audio/mp4", "aac_96k", false)],
    );
    let drm_only_track = make_track(
        "MONETIZE",
        180_937,
        180_891,
        vec![
            make_transcoding("cbc-encrypted-hls", "audio/mp4", "aac_160k", false),
            make_transcoding("ctr-encrypted-hls", "audio/mp4", "aac_160k", false),
        ],
    );

    assert!(!is_blocked_track(&full_track));
    assert!(!is_snipped_track(&full_track));
    assert!(is_playable_in_search(&full_track));

    assert!(is_snipped_track(&snip_policy_track));
    assert!(!is_playable_in_search(&snip_policy_track));

    assert!(is_snipped_track(&snip_transcoding_track));
    assert!(!is_playable_in_search(&snip_transcoding_track));

    assert!(is_blocked_track(&blocked_track));
    assert!(!is_playable_in_search(&blocked_track));

    assert!(!is_snipped_track(&drm_only_track));
    assert!(!is_playable_in_search(&drm_only_track));
}

#[test]
fn test_select_playable_transcoding_ranking() {
    let track = make_track(
        "ALLOW",
        200_000,
        200_000,
        vec![
            make_transcoding("cbc-encrypted-hls", "audio/mp4", "aac_160k", false),
            make_transcoding("hls", "audio/mpegurl", "abr_sq", false),
            make_transcoding("hls", "audio/mp4; codecs=\"mp4a.40.2\"", "aac_96k", false),
            make_transcoding("hls", "audio/mpeg", "mp3_1_0", false),
            make_transcoding("hls", "audio/mp4; codecs=\"mp4a.40.2\"", "aac_160k", false),
            make_transcoding("progressive", "audio/mpeg", "mp3_1_0", true),
        ],
    );
    let with_progressive = make_track(
        "ALLOW",
        200_000,
        200_000,
        vec![
            make_transcoding("hls", "audio/mp4; codecs=\"mp4a.40.2\"", "aac_160k", false),
            make_transcoding("progressive", "audio/mpeg", "mp3_1_0", false),
        ],
    );

    assert_eq!(select_playable_transcoding(&track).map(|t| t.preset.as_str()), Some("aac_160k"));
    assert_eq!(
        select_playable_transcoding(&with_progressive).map(|t| t.format.protocol.as_str()),
        Some("progressive")
    );
}

#[test]
fn test_effective_duration_ms() {
    let snip_track = make_track("SNIP", 30_000, 212_584, vec![]);
    let zero_dur_track = make_track("ALLOW", 0, 180_000, vec![]);

    assert_eq!(effective_duration_ms(&snip_track, false), 30_000);
    assert_eq!(effective_duration_ms(&snip_track, true), 212_584);
    assert_eq!(effective_duration_ms(&zero_dur_track, false), 180_000);
}

#[test]
fn test_id_artwork_and_url_helpers() {
    let html = r#"<script src="https://a-v2.sndcdn.com/assets/55-abc123.js"></script><script src="https://a-v2.sndcdn.com/assets/57-def456.js"></script>"#;
    let js = r#"var cfg={client_id:"wWpjnJprPZHR7iMxKjkXiVEcOEGPrC6t"};"#;

    let id = parse_sc_id("app.moosync.soundcloud:498655485");
    let bad_id = parse_sc_id("app.moosync.soundcloud:abc");
    let upgraded = upgrade_artwork_url("https://i1.sndcdn.com/artworks-abc-large.jpg");
    let assets = extract_asset_urls(html);
    let cid = extract_client_id(js);
    let url = append_query_params(
        "https://api-v2.soundcloud.com/search/tracks?offset=0",
        &[("q", "daft punk"), ("client_id", "abc")],
    );

    assert_eq!(id, Ok(498_655_485));
    assert!(bad_id.is_err());
    assert_eq!(upgraded, "https://i1.sndcdn.com/artworks-abc-t500x500.jpg");
    assert_eq!(
        assets,
        vec![
            "https://a-v2.sndcdn.com/assets/55-abc123.js".to_string(),
            "https://a-v2.sndcdn.com/assets/57-def456.js".to_string(),
        ]
    );
    assert_eq!(cid.as_deref(), Some("wWpjnJprPZHR7iMxKjkXiVEcOEGPrC6t"));
    assert_eq!(
        url.as_deref(),
        Ok("https://api-v2.soundcloud.com/search/tracks?offset=0&q=daft+punk&client_id=abc")
    );
}
