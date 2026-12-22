use soloist_parser::{
    is_another_session_running, is_bind_failure, is_error_line, next_candidate_port,
    parse_listening_port,
};

#[test]
fn test_parse_listening_port() {
    assert_eq!(
        parse_listening_port("INFO websocket server listening on 127.0.0.1:9090"),
        Some(9090)
    );
    assert_eq!(
        parse_listening_port("websocket server listening on [::1]:9091 (ready)"),
        Some(9091)
    );
    assert_eq!(parse_listening_port("some other log"), None);
}

#[test]
fn test_is_bind_failure() {
    assert!(is_bind_failure("Error: Address already in use (os error 98)"));
    assert!(is_bind_failure("Failed to bind websocket listener: AddrInUse"));
    assert!(is_bind_failure("bind error: os error 48"));
    assert!(!is_bind_failure("websocket server listening on 127.0.0.1:9090"));
}

#[test]
fn test_is_another_session_running() {
    assert!(is_another_session_running(
        "Error: another session is running for data directory \"/data/data/app.moosync.android/files/extension_data/app.moosync.spotify/soloist_data\"."
    ));
    assert!(is_another_session_running("ANOTHER SESSION IS RUNNING"));
    assert!(!is_another_session_running(
        "Error: Address already in use (os error 98)"
    ));
    assert!(!is_another_session_running(
        "websocket server listening on 127.0.0.1:9090"
    ));
}

#[test]
fn test_is_error_line() {
    assert!(is_error_line("thread 'main' panicked at ..."));
    assert!(is_error_line("FATAL: audio init failed"));
    assert!(is_error_line("ERROR: connection dropped"));
    assert!(!is_error_line("Connected to Spotify Connect"));
}

#[test]
fn test_next_candidate_port() {
    assert_eq!(next_candidate_port(9090), 9091);
    assert_eq!(next_candidate_port(64999), 65000);
    assert_eq!(next_candidate_port(65000), 9091);
    assert_eq!(next_candidate_port(65535), 9091);
}
