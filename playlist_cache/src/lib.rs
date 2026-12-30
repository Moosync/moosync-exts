//! Decides how a playlist is cached: which song comes next, how the results
//! are counted and what the user is told.

#[cfg(test)]
mod lib_test;

/// What happened to a song that Moosync was asked to cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongResult {
    /// The song was downloaded into the audio cache.
    Cached,
    /// The song is a local file or was cached before.
    Ready,
    Failed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    pub cached: usize,
    pub ready: usize,
    pub failed: usize,
}

impl Progress {
    fn finished(self) -> usize {
        self.cached
            .saturating_add(self.ready)
            .saturating_add(self.failed)
    }

    fn with(mut self, result: SongResult) -> Self {
        let count = match result {
            SongResult::Cached => &mut self.cached,
            SongResult::Ready => &mut self.ready,
            SongResult::Failed => &mut self.failed,
        };
        *count = count.saturating_add(1);
        self
    }

    fn summary(self, total: usize) -> String {
        let Self {
            cached,
            ready,
            failed,
        } = self;
        if failed > 0 {
            format!("Cached {cached} song(s) ({ready} ready, {failed} failed)")
        } else if cached == 0 {
            format!("All {total} song(s) are already cached or local")
        } else {
            format!("Cached {cached} song(s) ({ready} already cached/local)")
        }
    }
}

/// What Moosync should do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub message: Option<String>,
    /// Position of the song to cache, or `None` when the playlist is done.
    pub song: Option<usize>,
    pub progress: Progress,
}

impl Step {
    fn done(message: String, progress: Progress) -> Self {
        Self {
            message: Some(message),
            song: None,
            progress,
        }
    }
}

/// Starts caching a playlist of `total` songs.
pub fn start(total: usize, is_cache_disabled: bool) -> Step {
    let progress = Progress::default();
    if total == 0 {
        return Step::done("No songs in playlist to cache".to_string(), progress);
    }
    if is_cache_disabled {
        return Step::done("Audio cache is disabled in Settings".to_string(), progress);
    }
    Step {
        message: Some(format!("Caching {total} song(s)...")),
        song: Some(0),
        progress,
    }
}

/// Continues after the song at position `progress.finished()` was handled.
pub fn resume(total: usize, progress: Progress, result: SongResult) -> Step {
    let progress = progress.with(result);
    let next = progress.finished();
    if next >= total {
        return Step::done(progress.summary(total), progress);
    }
    Step {
        message: None,
        song: Some(next),
        progress,
    }
}
