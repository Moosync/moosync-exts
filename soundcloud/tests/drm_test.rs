use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use soundcloud_drm::{
    build_widevine_license_url, extract_widevine_pssh_uri, load_widevine_device_from_bytes,
    load_widevine_device_from_path, parse_pssh_from_uri, resolve_master_playlist_variant,
};

const SAMPLE_WIDEVINE_PSSH_B64: &str =
    "AAAAW3Bzc2gAAAAA7e+LqXnWSs6jyCfc1R0h7QAAADsIARIQ62dqu8s0Xpa7z2FmMPGj2hoNd2lkZXZpbmVfdGVzdCIQZmtqM2xqYVNkZmFsa3IzaioCSEQyAA==";

#[test]
fn test_load_widevine_device_from_bytes_rejects_empty_and_invalid() {
    let empty = load_widevine_device_from_bytes(b"");
    let invalid = load_widevine_device_from_bytes(b"not a wvd file");

    assert!(empty.is_err());
    assert!(invalid.is_err());
}

#[test]
fn test_load_widevine_device_from_path_missing_empty_and_invalid() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base_dir = std::env::temp_dir().join(format!(
        "soundcloud_drm_test_{}_{}",
        std::process::id(),
        stamp
    ));
    fs::create_dir_all(&base_dir).unwrap();
    let missing_path = base_dir.join("missing.wvd");
    let empty_path = base_dir.join("empty.wvd");
    let invalid_path = base_dir.join("invalid.wvd");
    fs::write(&empty_path, b"").unwrap();
    fs::write(&invalid_path, b"corrupt wvd").unwrap();

    let missing_res = load_widevine_device_from_path(&missing_path);
    let empty_res = load_widevine_device_from_path(&empty_path);
    let invalid_res = load_widevine_device_from_path(&invalid_path);

    assert!(matches!(missing_res, Ok(None)));
    assert!(matches!(empty_res, Ok(None)));
    assert!(invalid_res.is_err());

    let _ = fs::remove_dir_all(&base_dir);
}

#[test]
fn test_resolve_master_playlist_variant() {
    let master_url = "https://playback.media-streaming.soundcloud.cloud/cenc/master.m3u8?sig=1";
    let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=96000,CODECS=\"mp4a.40.2\"\n96k/playlist.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=256000,CODECS=\"mp4a.40.2\"\n256k/playlist.m3u8?sig=2\n";
    let media = "#EXTM3U\n#EXT-X-TARGETDURATION:10\n#EXTINF:10.0,\nseg0.m4s\n#EXT-X-ENDLIST\n";

    let resolved = resolve_master_playlist_variant(master_url, master);
    let from_media = resolve_master_playlist_variant(master_url, media);

    assert_eq!(
        resolved.as_deref(),
        Some("https://playback.media-streaming.soundcloud.cloud/cenc/256k/playlist.m3u8?sig=2")
    );
    assert_eq!(from_media, None);
}

#[test]
fn test_extract_widevine_pssh_uri_multi_drm_orders_and_fallback() {
    let widevine_uri = format!("data:text/plain;base64,{SAMPLE_WIDEVINE_PSSH_B64}");
    let playready_first = format!(
        "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES-CTR,URI=\"data:text/plain;base64,AAAA\",KEYFORMAT=\"com.microsoft.playready\"\n#EXT-X-KEY:METHOD=SAMPLE-AES-CTR,URI=\"{widevine_uri}\",KEYFORMAT=\"urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed\"\n"
    );
    let widevine_first = format!(
        "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES-CTR,URI=\"{widevine_uri}\",KEYFORMAT=\"urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed\"\n#EXT-X-KEY:METHOD=SAMPLE-AES-CTR,URI=\"data:text/plain;base64,BBBB\",KEYFORMAT=\"com.microsoft.playready\"\n"
    );
    let fallback_ctr = format!(
        "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES-CTR,URI=\"{widevine_uri}\"\n"
    );
    let fairplay_only =
        "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://asset-123\",KEYFORMAT=\"com.apple.streamingkeydelivery\"\n";

    let r1 = extract_widevine_pssh_uri(&playready_first);
    let r2 = extract_widevine_pssh_uri(&widevine_first);
    let r3 = extract_widevine_pssh_uri(&fallback_ctr);
    let r4 = extract_widevine_pssh_uri(fairplay_only);

    assert_eq!(r1.as_deref(), Some(widevine_uri.as_str()));
    assert_eq!(r2.as_deref(), Some(widevine_uri.as_str()));
    assert_eq!(r3.as_deref(), Some(widevine_uri.as_str()));
    assert_eq!(r4, None);
}

#[test]
fn test_parse_pssh_from_uri_box_and_raw_kid() {
    let box_uri = format!("data:text/plain;base64,{SAMPLE_WIDEVINE_PSSH_B64}");
    let kid = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    let kid_uri = format!("data:text/plain;base64,{}", STANDARD.encode(kid));
    let bad_uri = format!("data:text/plain;base64,{}", STANDARD.encode(b"short"));

    let from_box = parse_pssh_from_uri(&box_uri);
    let from_kid = parse_pssh_from_uri(&kid_uri);
    let from_bad = parse_pssh_from_uri(&bad_uri);

    assert!(from_box.is_ok());
    assert!(from_kid.is_ok());
    assert!(from_bad.is_err());
}

#[test]
fn test_build_widevine_license_url() {
    let url = build_widevine_license_url(
        "https://license.media-streaming.soundcloud.cloud/playback/widevine",
        "jwe.abc+123",
    )
    .unwrap();

    assert_eq!(
        url,
        "https://license.media-streaming.soundcloud.cloud/playback/widevine?license_token=jwe.abc%2B123"
    );
}
