use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use soundcloud_auth::{
    OAUTH_REFRESH_TOKEN_KEY, OAUTH_TOKEN_KEY, build_auth_header, build_refresh_token_body,
    extract_jwt_client_id, extract_token_from_text, extract_tokens_from_cookies,
};

#[test]
fn test_extract_tokens_from_cookies_both_and_last_wins() {
    let entries = vec![
        (OAUTH_TOKEN_KEY.to_string(), "old_token".to_string()),
        (OAUTH_TOKEN_KEY.to_string(), "OAuth fresh_token".to_string()),
        (OAUTH_TOKEN_KEY.to_string(), "   ".to_string()),
        (
            OAUTH_REFRESH_TOKEN_KEY.to_string(),
            "refresh_123".to_string(),
        ),
    ];

    let tokens = extract_tokens_from_cookies(&entries, "").unwrap();

    assert_eq!(tokens.oauth_token, "fresh_token");
    assert_eq!(tokens.refresh_token.as_deref(), Some("refresh_123"));
}

#[test]
fn test_extract_tokens_from_cookies_only_oauth_and_fallback_uri() {
    let only_oauth = vec![(OAUTH_TOKEN_KEY.to_string(), "jwt_abc".to_string())];
    let fallback_uri = "https://soundcloud.com/signin?oauth_token=from_uri&oauth_refresh_token=ref_uri";

    let from_entries = extract_tokens_from_cookies(&only_oauth, "").unwrap();
    let from_uri = extract_tokens_from_cookies(&[], fallback_uri).unwrap();
    let missing = extract_tokens_from_cookies(&[], "https://soundcloud.com/");

    assert_eq!(from_entries.oauth_token, "jwt_abc");
    assert_eq!(from_entries.refresh_token, None);
    assert_eq!(from_uri.oauth_token, "from_uri");
    assert_eq!(from_uri.refresh_token.as_deref(), Some("ref_uri"));
    assert_eq!(missing, None);
}

#[test]
fn test_extract_token_from_text_formats() {
    let bare = extract_token_from_text("2-12345-67890", &[OAUTH_TOKEN_KEY]);
    let cookie_str = extract_token_from_text(
        "sc_anonymous_id=1; oauth_token=tok_from_cookie; other=2",
        &[OAUTH_TOKEN_KEY],
    );
    let prefixed = extract_token_from_text("Bearer tok_bearer", &[OAUTH_TOKEN_KEY]);
    let url_no_token = extract_token_from_text("https://soundcloud.com/discover", &[OAUTH_TOKEN_KEY]);

    assert_eq!(bare.as_deref(), Some("2-12345-67890"));
    assert_eq!(cookie_str.as_deref(), Some("tok_from_cookie"));
    assert_eq!(prefixed.as_deref(), Some("tok_bearer"));
    assert_eq!(url_no_token, None);
}

#[test]
fn test_extract_jwt_client_id() {
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
    let payload_with_id = URL_SAFE_NO_PAD.encode(br#"{"client_id":"abc123client","sub":"u1"}"#);
    let payload_without_id = URL_SAFE_NO_PAD.encode(br#"{"sub":"u1"}"#);
    let jwt_with_id = format!("OAuth {header}.{payload_with_id}.sig");
    let jwt_without_id = format!("{header}.{payload_without_id}.sig");

    let found = extract_jwt_client_id(&jwt_with_id);
    let missing = extract_jwt_client_id(&jwt_without_id);
    let opaque = extract_jwt_client_id("2-12345-67890");

    assert_eq!(found.as_deref(), Some("abc123client"));
    assert_eq!(missing, None);
    assert_eq!(opaque, None);
}

#[test]
fn test_build_headers_and_refresh_body() {
    let h1 = build_auth_header("abc");
    let h2 = build_auth_header("OAuth abc");
    let h3 = build_auth_header("Bearer abc");
    let body = build_refresh_token_body("cid 1", "ref+tok");

    assert_eq!(h1, "OAuth abc");
    assert_eq!(h2, "OAuth abc");
    assert_eq!(h3, "OAuth abc");
    assert_eq!(
        body,
        "client_id=cid+1&grant_type=refresh_token&refresh_token=ref%2Btok"
    );
}
