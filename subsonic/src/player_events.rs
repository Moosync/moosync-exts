//! Player lifecycle event handlers for reporting Now Playing state to Subsonic.

use moosync_edk::{
    MoosyncResult,
    api::{PlayerEvents, get_current_song},
    error,
    types::{GetCurrentSongRequest, SongChangedRequest},
};

use crate::SubsonicExtension;
use crate::mapper::{is_subsonic_song, song_raw_id};

impl PlayerEvents for SubsonicExtension {
    /// Reports newly playing Subsonic tracks as Now Playing when scrobbling is enabled.
    fn song_changed(&self, req: SongChangedRequest) -> MoosyncResult<()> {
        let song = req.song.or_else(|| {
            get_current_song(GetCurrentSongRequest {})
                .ok()
                .and_then(|resp| resp.song)
        });
        let Some(song) = song else {
            return Ok(());
        };
        if !is_subsonic_song(&song) {
            return Ok(());
        }
        let Some(raw_id) = song_raw_id(&song) else {
            return Ok(());
        };

        let session = self.session.lock().unwrap();
        if !session.is_connected() || !session.scrobble_enabled() {
            return Ok(());
        }
        if let Err(err) = session.scrobble(&raw_id, None, false) {
            error!("Failed to report Subsonic now playing for {raw_id}: {err}");
        }
        Ok(())
    }
}
