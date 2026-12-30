use crate::{Progress, SongResult, resume, start};

/// Caches a playlist with the given results and returns every message and the
/// order in which songs were requested.
fn cache(results: &[SongResult]) -> (Vec<String>, Vec<usize>) {
    let mut messages = Vec::new();
    let mut order = Vec::new();
    let mut step = start(results.len(), false);
    loop {
        messages.extend(step.message.take());
        let Some(song) = step.song else {
            return (messages, order);
        };
        order.push(song);
        step = resume(results.len(), step.progress, results[song]);
    }
}

#[test]
fn test_every_song_is_cached_once_in_order() {
    let (_, order) = cache(&[SongResult::Cached; 4]);

    assert_eq!(order, vec![0, 1, 2, 3]);
}

#[test]
fn test_a_failed_song_does_not_stop_the_playlist() {
    let (messages, order) = cache(&[SongResult::Failed, SongResult::Ready, SongResult::Cached]);

    assert_eq!(order, vec![0, 1, 2]);
    assert_eq!(
        messages,
        vec![
            "Caching 3 song(s)...",
            "Cached 1 song(s) (1 ready, 1 failed)"
        ]
    );
}

#[test]
fn test_summary_of_a_playlist_that_was_ready() {
    let (messages, _) = cache(&[SongResult::Ready; 2]);

    assert_eq!(messages[1], "All 2 song(s) are already cached or local");
}

#[test]
fn test_summary_of_newly_cached_songs() {
    let (messages, _) = cache(&[SongResult::Cached, SongResult::Ready]);

    assert_eq!(messages[1], "Cached 1 song(s) (1 already cached/local)");
}

#[test]
fn test_empty_playlist_is_reported_before_a_disabled_cache() {
    let step = start(0, true);

    assert_eq!(
        step.message.as_deref(),
        Some("No songs in playlist to cache")
    );
    assert_eq!(step.song, None);
}

#[test]
fn test_disabled_cache_requests_no_song() {
    let step = start(3, true);

    assert_eq!(
        step.message.as_deref(),
        Some("Audio cache is disabled in Settings")
    );
    assert_eq!(step.song, None);
}

#[test]
fn test_impossible_progress_ends_the_playlist() {
    let progress = Progress {
        cached: usize::MAX,
        ready: usize::MAX,
        failed: 0,
    };

    let step = resume(3, progress, SongResult::Cached);

    assert_eq!(step.song, None);
}
