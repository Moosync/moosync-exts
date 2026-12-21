use guidance_helper::{
    MISSING_CREDENTIALS_INSTRUCTIONS, PAIRING_INSTRUCTIONS, PairingOutcome,
    UPDATE_HASHES_WORKFLOW_URL, is_hash_mismatch_error, pairing_extra_content,
};

#[test]
fn test_is_hash_mismatch_error_detects_manifest_and_checksum_errors() {
    assert!(is_hash_mismatch_error(
        "Binary hash abc123 is not declared in manifest permissions"
    ));
    assert!(is_hash_mismatch_error("Soloist HASH MISMATCH for sha256"));
    assert!(is_hash_mismatch_error("checksum verification failed"));
    assert!(!is_hash_mismatch_error("Failed to fetch soloist binary: timeout"));
    assert!(!is_hash_mismatch_error("Connection refused"));
}

#[test]
fn test_pairing_extra_content_non_premium_and_already_paired_return_none() {
    assert_eq!(pairing_extra_content(&PairingOutcome::NotPremium), None);
    assert_eq!(pairing_extra_content(&PairingOutcome::AlreadyPaired), None);
}

#[test]
fn test_pairing_extra_content_spawned_shows_pairing_instructions() {
    assert_eq!(
        pairing_extra_content(&PairingOutcome::Spawned),
        Some(PAIRING_INSTRUCTIONS.to_string())
    );
}

#[test]
fn test_pairing_extra_content_missing_api_key_guides_user_to_settings() {
    let msg = pairing_extra_content(&PairingOutcome::MissingApiKey)
        .expect("missing api key should return markdown guidance");
    assert!(msg.contains("Soloist API Key"));
    assert!(msg.contains("Settings > Extensions > Spotify"));
}

#[test]
fn test_pairing_extra_content_hash_mismatch_links_workflow() {
    let err = "Binary hash deadbeef is not declared in manifest permissions";
    let msg = pairing_extra_content(&PairingOutcome::HashMismatch(err.to_string()))
        .expect("hash mismatch should return markdown guidance");
    assert!(msg.contains(UPDATE_HASHES_WORKFLOW_URL));
    assert!(msg.contains("deadbeef"));
}

#[test]
fn test_pairing_extra_content_spawn_failed_includes_troubleshooting_and_error() {
    let err = "Failed to fetch soloist binary: HTTP 503";
    let msg = pairing_extra_content(&PairingOutcome::SpawnFailed(err.to_string()))
        .expect("spawn failed should return markdown guidance");
    assert!(msg.contains(err));
    assert!(msg.contains("Settings > Extensions > Spotify"));
}

#[test]
fn test_missing_credentials_instructions_mentions_dashboard_and_settings() {
    assert!(MISSING_CREDENTIALS_INSTRUCTIONS.contains("https://developer.spotify.com/dashboard"));
    assert!(MISSING_CREDENTIALS_INSTRUCTIONS.contains("Client ID"));
    assert!(MISSING_CREDENTIALS_INSTRUCTIONS.contains("Client Secret"));
    assert!(MISSING_CREDENTIALS_INSTRUCTIONS.contains("Settings > Extensions > Spotify"));
}

#[test]
fn test_is_hash_mismatch_error_detects_undeclared_versioned_binary() {
    assert!(is_hash_mismatch_error(
        "Binary at /data/extension_data/app.moosync.spotify/bin/soloist_v2.0.0_2026-12-22 is outside allowed extension paths"
    ));
}
