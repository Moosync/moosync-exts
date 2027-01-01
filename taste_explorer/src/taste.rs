//! What the extension learned from the user's library, and the generated Taste
//! Mixes, saved on disk so that they are not worked out again every time.

use std::rc::Rc;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    engine::{
        config::{EngineMode, TasteConfig},
        context::LocalClock,
        features::TrackMetadata,
        profiles::{ListeningEvent, StoredProfiles, TasteProfileStore},
    },
    runtime::Clock,
};

const TASTE_KEY: &str = "taste::v2";
const DAY_SECS: i64 = 24 * 3_600;
const MAX_NEW_PLAYS: u64 = 20;

/// Storage that survives restarts. A failure to save only costs time later.
pub trait Storage {
    fn load(&self, key: &str) -> Option<Vec<u8>>;
    fn save(&self, key: &str, data: &[u8], ttl_secs: u64);
}

/// Sizes of the user's data, which are cheap to read. They tell whether the
/// data changed without sending all of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryState {
    pub plays: u64,
    pub songs: u64,
    pub playlist_songs: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Taste {
    pub profiles: TasteProfileStore,
    pub songs: Vec<TrackMetadata>,
    /// Plays, favorites and playlist songs the profiles are based on.
    pub event_count: usize,
    pub state: LibraryState,
    engine_mode: EngineMode,
    timezone_offset_minutes: i32,
    built_at: i64,
}

#[derive(Serialize, Deserialize)]
struct StoredTaste {
    profiles: StoredProfiles,
    songs: Vec<TrackMetadata>,
    event_count: usize,
    state: LibraryState,
    engine_mode: EngineMode,
    timezone_offset_minutes: i32,
    built_at: i64,
}

impl Taste {
    pub fn learn(
        events: &[ListeningEvent],
        songs: Vec<TrackMetadata>,
        state: LibraryState,
        config: &TasteConfig,
        now_secs: i64,
    ) -> Self {
        Self {
            profiles: TasteProfileStore::build_from_history(events, &songs, config, now_secs),
            songs,
            event_count: events.len(),
            state,
            engine_mode: config.engine_mode,
            timezone_offset_minutes: config.timezone_offset_minutes,
            built_at: now_secs,
        }
    }

    /// A tenth more plays are worth learning from, so that a new user's taste
    /// is picked up at once.
    fn allowed_new_plays(&self) -> u64 {
        (self.event_count as u64 / 10).clamp(1, MAX_NEW_PLAYS)
    }

    fn is_current(&self, config: &TasteConfig, state: LibraryState, clock: &Clock) -> bool {
        self.engine_mode == config.engine_mode
            && self.timezone_offset_minutes == config.timezone_offset_minutes
            && self.state.songs == state.songs
            && self.state.playlist_songs == state.playlist_songs
            && state
                .plays
                .checked_sub(self.state.plays)
                .is_some_and(|new_plays| new_plays < self.allowed_new_plays())
            && clock.is_fresh(self.built_at, DAY_SECS)
    }

    fn from_stored(stored: StoredTaste) -> Option<Self> {
        Some(Self {
            profiles: TasteProfileStore::from_stored(stored.profiles)?,
            songs: stored.songs,
            event_count: stored.event_count,
            state: stored.state,
            engine_mode: stored.engine_mode,
            timezone_offset_minutes: stored.timezone_offset_minutes,
            built_at: stored.built_at,
        })
    }

    fn to_stored(&self) -> StoredTaste {
        StoredTaste {
            profiles: self.profiles.to_stored(),
            songs: self.songs.clone(),
            event_count: self.event_count,
            state: self.state,
            engine_mode: self.engine_mode,
            timezone_offset_minutes: self.timezone_offset_minutes,
            built_at: self.built_at,
        }
    }
}

/// Everything a Taste Mix depends on. As long as none of it changes, the mix
/// stays exactly the same, even after new plays or a restart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixFactors {
    /// Settings, local day and time of day in readable form.
    description: String,
}

impl MixFactors {
    pub fn new(config: &TasteConfig, now_secs: i64) -> Self {
        let offset = config.timezone_offset_minutes;
        let local_day = (now_secs + i64::from(offset) * 60).div_euclid(DAY_SECS);
        let time_of_day = LocalClock::from_unix_seconds(now_secs, offset).time_of_day;
        // The offset only matters through the local day and time, so a mix
        // survives a change to daylight saving time.
        let settings = TasteConfig {
            timezone_offset_minutes: 0,
            ..config.clone()
        };
        Self {
            description: format!("{local_day} {} {settings:?}", time_of_day.key()),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct StoredMix {
    factors: MixFactors,
    tracks: Vec<TrackMetadata>,
}

/// Reads and writes everything above.
pub struct TasteStore {
    storage: Box<dyn Storage>,
    clock: Clock,
}

impl TasteStore {
    pub fn new(storage: Box<dyn Storage>, clock: Clock) -> Self {
        Self { storage, clock }
    }

    fn load<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        serde_json::from_slice(&self.storage.load(key)?).ok()
    }

    fn save(&self, key: &str, value: &impl Serialize, ttl_secs: i64) {
        if let Ok(data) = serde_json::to_vec(value) {
            self.storage.save(key, &data, ttl_secs.unsigned_abs());
        }
    }

    pub fn load_taste(&self) -> Option<Rc<Taste>> {
        Taste::from_stored(self.load(TASTE_KEY)?).map(Rc::new)
    }

    pub fn save_taste(&self, taste: &Taste) {
        self.save(TASTE_KEY, &taste.to_stored(), DAY_SECS);
    }

    pub fn is_current(&self, taste: &Taste, config: &TasteConfig, state: LibraryState) -> bool {
        taste.is_current(config, state, &self.clock)
    }

    pub fn load_mix(&self, playlist_id: &str, factors: &MixFactors) -> Option<Vec<TrackMetadata>> {
        let mix: StoredMix = self.load(&mix_key(playlist_id))?;
        (mix.factors == *factors).then_some(mix.tracks)
    }

    /// The local day is one of the factors, so no mix is needed for longer.
    pub fn save_mix(&self, playlist_id: &str, factors: MixFactors, tracks: Vec<TrackMetadata>) {
        self.save(
            &mix_key(playlist_id),
            &StoredMix { factors, tracks },
            DAY_SECS,
        );
    }
}

fn mix_key(playlist_id: &str) -> String {
    format!("mix::v1::{playlist_id}")
}
