use soundcloud_models::{
    ScMedia, ScMediaUrlResponse, ScTrack, ScTranscoding, ScTranscodingFormat, ScUser,
    append_query_params, effective_duration_ms, extract_asset_urls, extract_client_id,
    is_blocked_track, is_ctr_drm_transcoding, is_playable_in_search, is_snipped_track,
    parse_sc_id, resolve_artist_name, select_playable_transcoding, select_unencrypted_transcoding,
    upgrade_artwork_url,
};

fn make_transcoding(
    protocol: &str,
    mime_type: &str,
    preset: &str,
    quality: &str,
    snipped: bool,
) -> ScTranscoding {
    ScTranscoding {
        url: format!("https://api-v2.soundcloud.com/media/{protocol}/{preset}"),
        preset: preset.to_string(),
        quality: quality.to_string(),
        snipped,
        format: ScTranscodingFormat {
            protocol: protocol.to_string(),
            mime_type: mime_type.to_string(),
        },
    }
}

fn make_track(
    policy: &str,
    duration: u64,
    full_duration: u64,
    transcodings: Vec<ScTranscoding>,
) -> ScTrack {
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

    let u1 = resolve_artist_name(&with_username);
    let u2 = resolve_artist_name(&with_full_name);
    let u3 = resolve_artist_name(&with_first_last);
    let u4 = resolve_artist_name(&empty);

    assert_eq!(u1.as_deref(), Some("Daft Punk"));
    assert_eq!(u2.as_deref(), Some("Guy-Manuel"));
    assert_eq!(u3.as_deref(), Some("Flume Harley"));
    assert_eq!(u4, None);
}

#[test]
fn test_policy_and_search_filtering() {
    let full_track = make_track(
        "ALLOW",
        158_087,
        158_107,
        vec![make_transcoding(
            "hls",
            "audio/mp4; codecs=\"mp4a.40.2\"",
            "aac_96k",
            "lq",
            false,
        )],
    );
    let snip_policy_track = make_track(
        "SNIP",
        30_000,
        429_584,
        vec![make_transcoding(
            "progressive",
            "audio/mpeg",
            "mp3_1_0",
            "sq",
            true,
        )],
    );
    let snip_transcoding_track = make_track(
        "ALLOW",
        30_000,
        200_000,
        vec![make_transcoding("hls", "audio/mpeg", "mp3_1_0", "sq", true)],
    );
    let blocked_track = make_track(
        "BLOCK",
        320_357,
        320_357,
        vec![make_transcoding("hls", "audio/mp4", "aac_96k", "lq", false)],
    );
    let ctr_drm_track = make_track(
        "MONETIZE",
        180_937,
        180_891,
        vec![
            make_transcoding("cbc-encrypted-hls", "audio/mp4", "aac_160k", "sq", false),
            make_transcoding("ctr-encrypted-hls", "audio/mp4", "aac_160k", "sq", false),
        ],
    );
    let cbc_only_track = make_track(
        "MONETIZE",
        180_937,
        180_891,
        vec![make_transcoding(
            "cbc-encrypted-hls",
            "audio/mp4",
            "aac_160k",
            "sq",
            false,
        )],
    );

    let full_playable = is_playable_in_search(&full_track);
    let ctr_selected = select_playable_transcoding(&ctr_drm_track);
    let ctr_playable = is_playable_in_search(&ctr_drm_track);
    let cbc_playable = is_playable_in_search(&cbc_only_track);

    assert!(!is_blocked_track(&full_track));
    assert!(!is_snipped_track(&full_track));
    assert!(full_playable);

    assert!(is_snipped_track(&snip_policy_track));
    assert!(!is_playable_in_search(&snip_policy_track));

    assert!(is_snipped_track(&snip_transcoding_track));
    assert!(!is_playable_in_search(&snip_transcoding_track));

    assert!(is_blocked_track(&blocked_track));
    assert!(!is_playable_in_search(&blocked_track));

    assert!(!is_snipped_track(&ctr_drm_track));
    assert!(ctr_playable);
    assert!(ctr_selected.is_some_and(is_ctr_drm_transcoding));

    assert!(!cbc_playable);
}

#[test]
fn test_select_playable_transcoding_ranking() {
    let track = make_track(
        "ALLOW",
        200_000,
        200_000,
        vec![
            make_transcoding("cbc-encrypted-hls", "audio/mp4", "aac_160k", "sq", false),
            make_transcoding("hls", "audio/mpegurl", "abr_sq", "sq", false),
            make_transcoding(
                "hls",
                "audio/mp4; codecs=\"mp4a.40.2\"",
                "aac_96k",
                "lq",
                false,
            ),
            make_transcoding("hls", "audio/mpeg", "mp3_1_0", "sq", false),
            make_transcoding(
                "hls",
                "audio/mp4; codecs=\"mp4a.40.2\"",
                "aac_160k",
                "sq",
                false,
            ),
            make_transcoding("progressive", "audio/mpeg", "mp3_1_0", "sq", true),
        ],
    );
    let with_progressive = make_track(
        "ALLOW",
        200_000,
        200_000,
        vec![
            make_transcoding(
                "hls",
                "audio/mp4; codecs=\"mp4a.40.2\"",
                "aac_160k",
                "sq",
                false,
            ),
            make_transcoding("progressive", "audio/mpeg", "mp3_1_0", "sq", false),
        ],
    );

    let best_hls = select_playable_transcoding(&track);
    let best_progressive = select_playable_transcoding(&with_progressive);

    assert_eq!(best_hls.map(|t| t.preset.as_str()), Some("aac_160k"));
    assert_eq!(
        best_progressive.map(|t| t.format.protocol.as_str()),
        Some("progressive")
    );
}

#[test]
fn test_hq_and_drm_fallback_selection() {
    let go_plus_hq = make_track(
        "ALLOW",
        210_000,
        210_000,
        vec![
            make_transcoding("progressive", "audio/mpeg", "mp3_1_0", "sq", false),
            make_transcoding("ctr-encrypted-hls", "audio/mp4", "aac_256k", "hq", false),
            make_transcoding("hls", "audio/mp4", "aac_160k", "sq", false),
        ],
    );
    let go_plus_unencrypted_hq = make_track(
        "ALLOW",
        210_000,
        210_000,
        vec![
            make_transcoding("ctr-encrypted-hls", "audio/mp4", "aac_256k", "hq", false),
            make_transcoding("hls", "audio/mp4", "aac_256k", "hq", false),
            make_transcoding("progressive", "audio/mpeg", "mp3_1_0", "sq", false),
        ],
    );

    let best_hq = select_playable_transcoding(&go_plus_hq);
    let fallback_unenc = select_unencrypted_transcoding(&go_plus_hq);
    let best_unenc_hq = select_playable_transcoding(&go_plus_unencrypted_hq);

    assert_eq!(
        best_hq.map(|t| (t.format.protocol.as_str(), t.preset.as_str())),
        Some(("ctr-encrypted-hls", "aac_256k"))
    );
    assert_eq!(
        fallback_unenc.map(|t| t.format.protocol.as_str()),
        Some("progressive")
    );
    assert_eq!(
        best_unenc_hq.map(|t| (t.format.protocol.as_str(), t.preset.as_str())),
        Some(("hls", "aac_256k"))
    );
}

#[test]
fn test_media_url_response_deserializes_license_auth_token() {
    let raw = r#"{"url":"https://playback.media-streaming.soundcloud.cloud/cenc/playlist.m3u8","licenseAuthToken":"jwe.token.here"}"#;

    let parsed: ScMediaUrlResponse = serde_json::from_str(raw).unwrap();

    assert_eq!(
        parsed.url,
        "https://playback.media-streaming.soundcloud.cloud/cenc/playlist.m3u8"
    );
    assert_eq!(parsed.license_auth_token.as_deref(), Some("jwe.token.here"));
}

#[test]
fn test_effective_duration_ms() {
    let snip_track = make_track("SNIP", 30_000, 212_584, vec![]);
    let zero_dur_track = make_track("ALLOW", 0, 180_000, vec![]);

    let snip_dur = effective_duration_ms(&snip_track, false);
    let snip_full = effective_duration_ms(&snip_track, true);
    let zero_dur = effective_duration_ms(&zero_dur_track, false);

    assert_eq!(snip_dur, 30_000);
    assert_eq!(snip_full, 212_584);
    assert_eq!(zero_dur, 180_000);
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
