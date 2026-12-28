use credentials_lib::{bundled_credentials, parse_python_tidal_session};

#[test]
fn test_bundled_credentials_non_empty() {
    let creds = bundled_credentials();

    assert!(creds.is_valid());
    assert!(!creds.client_id.is_empty());
    assert!(!creds.client_secret.is_empty());
}

#[test]
fn test_parse_python_tidal_two_stage() {
    let sample = r#"
        self.client_id = base64.b64decode(
            base64.b64decode(b"WmxneVNuaGtiVzUw")
            + base64.b64decode(b"V2xkTE1HbDRWQT09")
        ).decode("utf-8")
        self.client_secret = base64.b64decode(
            base64.b64decode(b"TVU1dU9VRm1SRUZxZUhKblNrWktZa3RPVjB4bFFY")
            + base64.b64decode(b"bExSMVpIYlVsT2RWaFFVRXhJVmxoQmRuaEJaejA9")
        ).decode("utf-8")
    "#;

    let parsed = parse_python_tidal_session(sample);

    assert_eq!(parsed, Some(bundled_credentials()));
}

#[test]
fn test_parse_python_tidal_single_stage() {
    let sample = r#"
        self.client_id = base64.b64decode(b"dGVzdF9pZA==").decode("utf-8")
        self.client_secret = base64.b64decode(b'dGVzdF9zZWNyZXQ=').decode("utf-8")
    "#;

    let parsed = parse_python_tidal_session(sample).unwrap();

    assert_eq!(parsed.client_id, "test_id");
    assert_eq!(parsed.client_secret, "test_secret");
}

#[test]
fn test_parse_python_tidal_invalid_or_missing() {
    let missing_secret = r#"
        self.client_id = base64.b64decode(b"dGVzdF9pZA==").decode("utf-8")
    "#;
    let invalid_base64 = r#"
        self.client_id = base64.b64decode(b"!!!invalid!!!").decode("utf-8")
        self.client_secret = base64.b64decode(b"dGVzdF9zZWNyZXQ=").decode("utf-8")
    "#;

    assert_eq!(parse_python_tidal_session(""), None);
    assert_eq!(parse_python_tidal_session(missing_secret), None);
    assert_eq!(parse_python_tidal_session(invalid_base64), None);
}
