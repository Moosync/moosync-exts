use std::cell::Cell;

#[path = "../src/soloist/provision_state.rs"]
mod provision_state;

use provision_state::{DOWNLOAD_ALREADY_ATTEMPTED_ERR, ProvisionState};

#[test]
fn test_run_once_caches_download_failure_without_retry() {
    let state = ProvisionState::new();
    let attempts = Cell::new(0);

    let first = state.run_once(|| {
        attempts.set(attempts.get() + 1);
        Err("HTTP 500".to_string())
    });
    let second = state.run_once(|| {
        attempts.set(attempts.get() + 1);
        Ok(())
    });

    assert_eq!(first, Err("HTTP 500".to_string()));
    assert_eq!(second, Err("HTTP 500".to_string()));
    assert_eq!(attempts.get(), 1);
    assert!(state.has_failure());
    assert_eq!(state.cached_error(), Some("HTTP 500".to_string()));
    assert_eq!(state.can_retry(), Err("HTTP 500".to_string()));
}

#[test]
fn test_run_once_prevents_second_attempt_after_success() {
    let state = ProvisionState::new();
    let attempts = Cell::new(0);

    let first = state.run_once(|| {
        attempts.set(attempts.get() + 1);
        Ok(())
    });
    let second = state.run_once(|| {
        attempts.set(attempts.get() + 1);
        Ok(())
    });

    assert_eq!(first, Ok(()));
    assert_eq!(second, Err(DOWNLOAD_ALREADY_ATTEMPTED_ERR.to_string()));
    assert_eq!(attempts.get(), 1);
    assert!(!state.has_failure());
    assert_eq!(state.cached_error(), None);
    assert_eq!(state.can_retry(), Ok(false));
}

#[test]
fn test_record_error_blocks_subsequent_run_once() {
    let state = ProvisionState::new();
    let attempts = Cell::new(0);

    state.record_error("Failed to open bundled glibc".to_string());
    let result = state.run_once(|| {
        attempts.set(attempts.get() + 1);
        Ok(())
    });

    assert_eq!(result, Err("Failed to open bundled glibc".to_string()));
    assert_eq!(attempts.get(), 0);
    assert!(state.has_failure());
    assert_eq!(state.cached_error(), Some("Failed to open bundled glibc".to_string()));
    assert_eq!(
        state.can_retry(),
        Err("Failed to open bundled glibc".to_string())
    );
    assert_eq!(ProvisionState::new().can_retry(), Ok(true));
}
