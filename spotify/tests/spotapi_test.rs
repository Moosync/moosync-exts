use spotapi_helpers::{
    decode_totp_secret, extract_query_hashes, extract_search_chunk_url, extract_totp_secret,
    extract_web_player_js_url, generate_totp_at,
};

#[test]
fn test_extract_web_player_js_url() {
    let html = r#"
        <script src="https://open.spotifycdn.com/cdn/generated/manifest-web-player.1609946b.js"></script>
        <script src="https://open.spotifycdn.com/cdn/build/web-player/web-player.e7bac7ea.js"></script>
    "#;
    assert_eq!(
        extract_web_player_js_url(html).as_deref(),
        Some("https://open.spotifycdn.com/cdn/build/web-player/web-player.e7bac7ea.js")
    );
    assert_eq!(extract_web_player_js_url("<html>no bundle</html>"), None);
}

#[test]
fn test_extract_totp_secret_picks_highest_version() {
    let bundle = r#"
        foo={secret:"oldsecret",version:59},
        bar={secret:'newsecret',version:61},
        baz={secret:"midsecret",version:60}
    "#;
    assert_eq!(
        extract_totp_secret(bundle),
        Some(("newsecret".to_string(), 61))
    );
    assert_eq!(extract_totp_secret("no secret here"), None);
}

#[test]
fn test_extract_query_hashes_and_search_chunk() {
    let bundle = r#"
        {12:"xpui-routes-search",13:"other"},{12:"a1b2c3d4e5",13:"deadbeef"}
        x("getTrack","query","e7b1bf4e95cb3d733d48b442f93006e9712fd504e8b88d7a82e6e3bac9306a6b")
    "#;
    let hashes = extract_query_hashes(bundle);
    assert_eq!(
        hashes.get("getTrack").map(String::as_str),
        Some("e7b1bf4e95cb3d733d48b442f93006e9712fd504e8b88d7a82e6e3bac9306a6b")
    );
    assert_eq!(
        extract_search_chunk_url(bundle).as_deref(),
        Some("https://open.spotifycdn.com/cdn/build/web-player/xpui-routes-search.a1b2c3d4e5.js")
    );
}

#[test]
fn test_decode_totp_secret_and_generate_otp() {
    let decoded = decode_totp_secret("abc");
    assert_eq!(decoded, b"104104104");
    let otp = generate_totp_at(&decoded, 1_700_000_010).expect("totp generation should succeed");
    assert_eq!(otp.len(), 6);
    assert!(otp.chars().all(|c| c.is_ascii_digit()));
    assert_eq!(otp, generate_totp_at(&decoded, 1_700_000_039).unwrap());
}
