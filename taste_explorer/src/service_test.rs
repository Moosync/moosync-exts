use std::{cell::RefCell, collections::HashMap, rc::Rc};

use rstest::rstest;
use songs_proto::moosync::types::{
    Artist, Genre, InnerSong, ListeningHistoryEntry, Song, SongType,
};

use crate::{
    engine::config::{EngineMode, LanguageMode, VibePreference},
    playlists::TASTE_MIX_PREFIX,
    runtime::{Clock, HttpQueue, Step, TaskRunner},
    service::{Library, Operation, Output, RecommendationService, Settings, SmartPlaylistInput},
    songs::song_to_metadata,
    taste::{LibraryState, Storage},
};

const NOW: i64 = 1_767_100_000;

type Responses = fn(&str) -> Option<Vec<u8>>;

#[derive(Clone, Default)]
struct FakeDisk(Rc<RefCell<HashMap<String, Vec<u8>>>>);

impl Storage for FakeDisk {
    fn load(&self, key: &str) -> Option<Vec<u8>> {
        self.0.borrow().get(key).cloned()
    }

    fn save(&self, key: &str, data: &[u8], _ttl_secs: u64) {
        self.0.borrow_mut().insert(key.to_string(), data.to_vec());
    }
}

struct Harness {
    disk: FakeDisk,
    clock: Clock,
    service: Rc<RecommendationService>,
    tasks: TaskRunner<Output>,
    respond: Responses,
    epoch: u64,
    requests: Vec<String>,
}

impl Harness {
    fn new(respond: Responses) -> Self {
        Self::with_disk(respond, FakeDisk::default())
    }

    fn with_disk(respond: Responses, disk: FakeDisk) -> Self {
        let clock = Clock::default();
        clock.set(NOW);
        let http = HttpQueue::default();
        Self {
            service: Rc::new(RecommendationService::new(
                http.clone(),
                clock.clone(),
                Box::new(disk.clone()),
            )),
            disk,
            tasks: TaskRunner::new(http, clock.clone(), 1),
            clock,
            respond,
            epoch: 0,
            requests: Vec::new(),
        }
    }

    /// The same user data after the extension was started again.
    fn restarted(&self) -> Self {
        let harness = Self::with_disk(self.respond, self.disk.clone());
        harness.clock.set(self.clock.now());
        harness
    }

    fn cached(&self, operation: &Operation, settings: &Settings) -> Option<Output> {
        self.service.answer_from_cache(operation, settings)
    }

    fn spawn(&mut self, operation: Operation, settings: Settings, library: Library) -> u64 {
        self.service
            .learn(&settings, library, LibraryState::default());
        self.spawn_without_library(operation, settings)
    }

    fn spawn_without_library(&mut self, operation: Operation, settings: Settings) -> u64 {
        let service = Rc::clone(&self.service);
        let epoch = self.epoch;
        self.tasks
            .spawn(async move { service.run(operation, settings, Vec::new(), epoch).await })
    }

    fn step(&mut self, id: u64) -> Step<Output> {
        let (respond, requests) = (self.respond, &mut self.requests);
        self.tasks.step(id, |urls| {
            requests.extend(urls.to_vec());
            urls.iter().map(|url| respond(url)).collect()
        })
    }

    fn run(&mut self, operation: Operation, settings: Settings, library: Library) -> Output {
        let id = self.spawn(operation, settings, library);
        self.finish(id)
    }

    fn run_without_library(&mut self, operation: Operation, settings: Settings) -> Output {
        let id = self.spawn_without_library(operation, settings);
        self.finish(id)
    }

    fn finish(&mut self, id: u64) -> Output {
        for _ in 0..1_000 {
            if let Step::Done(output) = self.step(id) {
                return output;
            }
        }
        panic!("operation did not finish");
    }
}

fn no_network(_: &str) -> Option<Vec<u8>> {
    None
}

fn offline() -> Settings {
    Settings {
        online_discovery: Some(false),
        ..Settings::default()
    }
}

fn song(id: &str, title: &str, artist: &str, genre: &str) -> Song {
    Song {
        song: Some(InnerSong {
            id: Some(id.to_string()),
            title: Some(title.to_string()),
            path: Some(format!("/music/{id}.mp3")),
            r#type: SongType::Local as i32,
            ..Default::default()
        }),
        artists: vec![Artist {
            artist_name: Some(artist.to_string()),
            ..Default::default()
        }],
        genre: (!genre.is_empty())
            .then(|| Genre {
                genre_name: Some(genre.to_string()),
                ..Default::default()
            })
            .into_iter()
            .collect(),
        ..Default::default()
    }
}

fn library_of(songs: &[Song]) -> Library {
    Library::new(Vec::new(), &[], &[], songs)
}

fn ids(output: &Output) -> Vec<&str> {
    output
        .songs
        .iter()
        .filter_map(|song| song.song.as_ref()?.id.as_deref())
        .collect()
}

fn mix(name: &str) -> Operation {
    Operation::MixSongs {
        playlist_id: format!("{TASTE_MIX_PREFIX}{name}"),
    }
}

fn radio_library() -> [Song; 3] {
    [
        song("seed", "Brown Munde", "AP Dhillon", "Punjabi"),
        song("match", "Excuses", "AP Dhillon", "Punjabi"),
        song("other", "Symphony No 5", "Beethoven", "Classical"),
    ]
}

#[test]
fn test_settings_defaults() {
    let config = Settings::default().to_config();

    assert_eq!(config.engine_mode, EngineMode::AudioMl);
    assert_eq!(config.exploration_ratio, 0.45);
    assert_eq!(config.vibe_preference, VibePreference::Auto);
    assert_eq!(config.language_mode, LanguageMode::Auto);
    assert!(config.online_discovery);
}

#[rstest]
#[case(-5.0, 0.0)]
#[case(30.0, 0.3)]
#[case(500.0, 1.0)]
fn test_settings_exploration_is_clamped(#[case] percent: f64, #[case] expected: f32) {
    let settings = Settings {
        exploration_percent: Some(percent),
        engine_mode: Some("metadata_lite".to_string()),
        ..Settings::default()
    };

    let config = settings.to_config();

    assert_eq!(config.exploration_ratio, expected);
    assert_eq!(config.engine_mode, EngineMode::MetadataLite);
}

#[test]
fn test_list_mixes_returns_three_without_library() {
    let harness = Harness::new(no_network);

    let output = harness
        .service
        .answer_from_cache(&Operation::ListMixes, &Settings::default())
        .unwrap();

    assert_eq!(output.playlists.len(), 3);
    assert!(output.playlists.iter().all(|playlist| {
        playlist
            .playlist_id
            .as_deref()
            .is_some_and(|id| id.starts_with(TASTE_MIX_PREFIX))
    }));
}

#[test]
fn test_unknown_mix_is_empty_without_library() {
    let harness = Harness::new(no_network);

    let output = harness
        .service
        .answer_from_cache(&mix("nonsense"), &Settings::default());

    assert_eq!(output, Some(Output::default()));
}

#[test]
fn test_explore_uses_local_library() {
    let mut harness = Harness::new(no_network);
    let library = library_of(&[song("song-1", "Focus Track", "Artist One", "")]);

    let output = harness.run(Operation::Explore, offline(), library);

    assert_eq!(ids(&output), vec!["song-1"]);
    assert!(harness.requests.is_empty());
}

#[test]
fn test_explore_survives_a_network_outage() {
    let mut harness = Harness::new(no_network);
    let library = library_of(&radio_library());

    let output = harness.run(Operation::Explore, Settings::default(), library);

    assert_eq!(output.songs.len(), 3);
    assert!(!harness.requests.is_empty());
}

#[test]
fn test_explore_survives_malformed_responses() {
    let mut harness = Harness::new(|_| Some(b"<html>captive portal</html>".to_vec()));
    let library = library_of(&radio_library());

    let output = harness.run(Operation::Explore, Settings::default(), library);

    assert_eq!(output.songs.len(), 3);
}

#[rstest]
#[case(Operation::Explore)]
#[case(Operation::Autoplay { queue: Vec::new() })]
#[case(mix("taste_afternoon_focus"))]
fn test_empty_library_offline_is_empty(#[case] operation: Operation) {
    let mut harness = Harness::new(no_network);

    let output = harness.run(operation, offline(), Library::default());

    assert_eq!(output, Output::default());
}

#[test]
fn test_saved_playlist_songs_are_used_without_history() {
    let mut harness = Harness::new(no_network);
    let saved = [
        song("p1", "Night Drive", "Synth Artist", "Synthwave"),
        song("p2", "Neon Horizon", "Synth Artist", "Synthwave"),
    ];
    let all = [
        song("other", "Classical Piece", "Composer", "Classical"),
        saved[0].clone(),
        saved[1].clone(),
    ];
    let library = Library::new(Vec::new(), &[], &saved, &all);

    let output = harness.run(Operation::Explore, offline(), library);

    assert!(ids(&output).contains(&"p1") || ids(&output).contains(&"p2"));
}

#[test]
fn test_history_without_song_is_ignored() {
    let mut harness = Harness::new(no_network);
    let songs = radio_library();
    let history = vec![
        ListeningHistoryEntry::default(),
        ListeningHistoryEntry {
            song: Some(songs[0].clone()),
            started_at: NOW - 60,
            listened_seconds: 100.0,
            completed: true,
            ..Default::default()
        },
    ];
    let library = Library::new(history, &[], &[], &songs);

    let output = harness.run(Operation::Explore, offline(), library);

    assert_eq!(output.songs.len(), 3);
}

#[test]
fn test_autoplay_with_one_song_plays_similar_songs_without_the_seed() {
    let mut harness = Harness::new(no_network);
    let songs = radio_library();
    let operation = Operation::Autoplay {
        queue: vec![songs[0].clone()],
    };

    let output = harness.run(operation, offline(), library_of(&songs));

    assert_eq!(ids(&output)[0], "match");
    assert!(!ids(&output).contains(&"seed"));
}

#[test]
fn test_autoplay_excludes_the_queue_by_title_and_artist() {
    let mut harness = Harness::new(no_network);
    let songs = radio_library();
    let operation = Operation::Autoplay {
        queue: vec![
            song("youtube:1", " brown munde ", "ap dhillon", "Punjabi"),
            song("youtube:2", "Symphony No 5", "Beethoven", "Classical"),
        ],
    };

    let output = harness.run(operation, offline(), library_of(&songs));

    assert_eq!(ids(&output), vec!["match"]);
}

fn played(song: &Song) -> ListeningHistoryEntry {
    ListeningHistoryEntry {
        song: Some(song.clone()),
        started_at: NOW - 60,
        listened_seconds: 100.0,
        completed: true,
        ..Default::default()
    }
}

fn other_library() -> Library {
    library_of(&[song("new", "New Song", "New Artist", "Rock")])
}

const LOCAL_HOUR: i64 = 3_600;

#[test]
fn test_mix_survives_restart_skips_and_library_changes() {
    let mut harness = Harness::new(no_network);
    let operation = mix("taste_afternoon_focus");
    let generated = harness.run(operation.clone(), offline(), library_of(&radio_library()));

    let harness = harness.restarted();
    harness.service.sync_epoch(5);
    harness
        .service
        .learn(&offline(), other_library(), LibraryState::default());

    assert_eq!(harness.cached(&operation, &offline()), Some(generated));
}

#[test]
fn test_mix_made_offline_stays_when_online_again() {
    let mut harness = Harness::new(no_network);
    let operation = mix("taste_right_now");
    let generated = harness.run(
        operation.clone(),
        Settings::default(),
        library_of(&radio_library()),
    );

    harness.respond = |_| Some(b"{}".to_vec());

    assert_eq!(
        harness.cached(&operation, &Settings::default()),
        Some(generated)
    );
}

/// `NOW` is 13:06 UTC on a Tuesday, in the afternoon.
#[rstest]
#[case::same_afternoon(LOCAL_HOUR, true)]
#[case::evening(6 * LOCAL_HOUR, false)]
#[case::next_day(24 * LOCAL_HOUR, false)]
#[case::next_week(7 * 24 * LOCAL_HOUR, false)]
#[case::clock_set_back(-24 * LOCAL_HOUR, false)]
fn test_mix_changes_with_time_of_day_and_day(#[case] elapsed_secs: i64, #[case] is_kept: bool) {
    let mut harness = Harness::new(no_network);
    let operation = mix("taste_right_now");
    harness.run(operation.clone(), offline(), library_of(&radio_library()));

    harness.clock.set(NOW + elapsed_secs);

    assert_eq!(harness.cached(&operation, &offline()).is_some(), is_kept);
}

#[rstest]
#[case::vibe(Settings { vibe: Some("focus".to_string()), ..offline() })]
#[case::engine(Settings { engine_mode: Some("metadata_lite".to_string()), ..offline() })]
#[case::exploration(Settings { exploration_percent: Some(90.0), ..offline() })]
#[case::language_mode(Settings { language_mode: Some("language_mix".to_string()), ..offline() })]
#[case::languages(Settings { preferred_languages: Some("hi".to_string()), ..offline() })]
#[case::genres(Settings { preferred_genres: Some("rock".to_string()), ..offline() })]
#[case::online(Settings::default())]
#[case::other_time_zone(Settings { timezone_offset_minutes: 600, ..offline() })]
fn test_mix_changes_with_settings(#[case] changed: Settings) {
    let mut harness = Harness::new(no_network);
    let operation = mix("taste_right_now");
    harness.run(operation.clone(), offline(), library_of(&radio_library()));

    assert_eq!(harness.cached(&operation, &changed), None);
}

#[test]
fn test_same_mix_requested_twice_at_once_gives_the_same_songs() {
    let mut harness = Harness::new(no_network);
    let operation = mix("taste_right_now");
    let first = harness.spawn(
        operation.clone(),
        Settings::default(),
        library_of(&radio_library()),
    );
    let second = harness.spawn(operation, Settings::default(), other_library());

    let second_output = harness.finish(second);
    let first_output = harness.finish(first);

    assert_eq!(first_output, second_output);
}

#[test]
fn test_empty_mix_is_not_saved() {
    let mut harness = Harness::new(no_network);
    let operation = mix("taste_right_now");

    harness.run(operation.clone(), offline(), Library::default());

    assert_eq!(harness.cached(&operation, &offline()), None);
}

#[test]
fn test_taste_is_read_from_disk_after_a_restart() {
    let mut harness = Harness::new(no_network);
    let library = library_of(&radio_library());
    let before = harness.run(Operation::Explore, offline(), library);

    let mut harness = harness.restarted();
    let needs_library = harness
        .service
        .needs_library(&offline(), LibraryState::default());
    let after = harness.run_without_library(Operation::Explore, offline());

    assert!(!needs_library);
    assert_eq!(after, before);
}

#[test]
fn test_session_songs_are_used_with_saved_taste() {
    let mut harness = Harness::new(no_network);
    harness.service.learn(
        &offline(),
        library_of(&radio_library()),
        LibraryState::default(),
    );
    let service = Rc::clone(&harness.service);
    let session = vec![song_to_metadata(&radio_library()[2])];

    let id = harness
        .tasks
        .spawn(async move { service.run(Operation::Explore, offline(), session, 0).await });

    assert_eq!(harness.finish(id).songs.len(), 3);
}

#[rstest]
#[case::empty(b"")]
#[case::not_json(b"\xff\x00garbage")]
#[case::other_format(b"{}")]
fn test_damaged_data_is_replaced(#[case] data: &[u8]) {
    let mut harness = Harness::new(no_network);
    let operation = mix("taste_right_now");
    let generated = harness.run(operation.clone(), offline(), library_of(&radio_library()));
    for value in harness.disk.0.borrow_mut().values_mut() {
        *value = data.to_vec();
    }

    let mut harness = harness.restarted();
    let state = LibraryState::default();

    assert!(harness.service.needs_library(&offline(), state));
    assert_eq!(harness.cached(&operation, &offline()), None);
    let again = harness.run(operation, offline(), library_of(&radio_library()));
    assert_eq!(again, generated);
}

const STATE: LibraryState = LibraryState {
    plays: 100,
    songs: 50,
    playlist_songs: 10,
};

/// The taste is based on 100 plays, so it is kept for up to 9 new ones.
#[rstest]
#[case::unchanged(STATE, 0, false)]
#[case::few_plays(LibraryState { plays: 109, ..STATE }, 0, false)]
#[case::many_plays(LibraryState { plays: 110, ..STATE }, 0, true)]
#[case::history_removed(LibraryState { plays: 99, ..STATE }, 0, true)]
#[case::song_added(LibraryState { songs: 51, ..STATE }, 0, true)]
#[case::song_removed(LibraryState { songs: 49, ..STATE }, 0, true)]
#[case::favorite_added(LibraryState { playlist_songs: 11, ..STATE }, 0, true)]
#[case::almost_a_day(STATE, 24 * LOCAL_HOUR - 1, false)]
#[case::one_day(STATE, 24 * LOCAL_HOUR, true)]
#[case::clock_set_back(STATE, -1, true)]
fn test_library_is_needed_after_changes(
    #[case] state: LibraryState,
    #[case] elapsed_secs: i64,
    #[case] expected: bool,
) {
    let harness = Harness::new(no_network);
    let songs = radio_library();
    let history = vec![played(&songs[0]); 100];
    let library = Library::new(history, &[], &[], &songs);
    harness.service.learn(&offline(), library, STATE);

    harness.clock.set(NOW + elapsed_secs);

    assert_eq!(harness.service.needs_library(&offline(), state), expected);
}

#[rstest]
#[case::vibe(Settings { vibe: Some("focus".to_string()), ..offline() }, false)]
#[case::engine(Settings { engine_mode: Some("metadata_lite".to_string()), ..offline() }, true)]
#[case::time_zone(Settings { timezone_offset_minutes: 60, ..offline() }, true)]
fn test_library_is_needed_after_settings_that_change_the_taste(
    #[case] settings: Settings,
    #[case] expected: bool,
) {
    let harness = Harness::new(no_network);
    harness
        .service
        .learn(&offline(), library_of(&radio_library()), STATE);

    assert_eq!(harness.service.needs_library(&settings, STATE), expected);
}

#[test]
fn test_first_plays_are_learned_at_once() {
    let harness = Harness::new(no_network);
    let library = library_of(&radio_library());
    harness
        .service
        .learn(&offline(), library, LibraryState::default());

    let state = LibraryState {
        plays: 1,
        ..LibraryState::default()
    };

    assert!(harness.service.needs_library(&offline(), state));
}

#[test]
fn test_cache_is_not_used_after_the_clock_was_set_back() {
    let mut harness = Harness::new(no_network);
    harness.run(Operation::Explore, offline(), library_of(&radio_library()));

    harness.clock.set(NOW - 86_400);
    let cached = harness
        .service
        .answer_from_cache(&Operation::Explore, &offline());

    assert_eq!(cached, None);
}

#[test]
fn test_empty_results_are_not_cached() {
    let mut harness = Harness::new(no_network);

    harness.run(Operation::Explore, offline(), Library::default());

    let cached = harness
        .service
        .answer_from_cache(&Operation::Explore, &offline());
    assert_eq!(cached, None);
}

#[rstest]
#[case(0, true)]
#[case(1, true)]
#[case(2, false)]
fn test_only_a_newer_epoch_clears_the_cache(#[case] epoch: u64, #[case] cached: bool) {
    let mut harness = Harness::new(no_network);
    harness.epoch = 1;
    harness.service.sync_epoch(1);
    harness.run(Operation::Explore, offline(), library_of(&radio_library()));

    harness.service.sync_epoch(epoch);

    let answer = harness
        .service
        .answer_from_cache(&Operation::Explore, &offline());
    assert_eq!(answer.is_some(), cached);
}

#[test]
fn test_invalidation_during_generation_discards_the_stale_result() {
    let mut harness = Harness::new(no_network);
    let library = library_of(&radio_library());
    let id = harness.spawn(Operation::Explore, Settings::default(), library);
    let mut step = harness.step(id);

    harness.service.sync_epoch(1);
    while !matches!(step, Step::Done(_)) {
        step = harness.step(id);
    }

    let cached = harness
        .service
        .answer_from_cache(&Operation::Explore, &Settings::default());
    assert_eq!(cached, None);
}

#[test]
fn test_library_read_before_an_invalidation_is_not_cached() {
    let mut harness = Harness::new(no_network);
    harness.service.sync_epoch(1);

    harness.run(Operation::Explore, offline(), library_of(&radio_library()));

    let cached = harness
        .service
        .answer_from_cache(&Operation::Explore, &offline());
    assert_eq!(cached, None);
}

#[rstest]
#[case("My Mix", "", "auto", "My Mix")]
#[case("  ", "synthwave, pop", "auto", "Smart Mix · synthwave")]
#[case("", "", "focus", "Smart Mix · Focus")]
#[case("", "", "auto", "Smart Mix · Brown Munde")]
fn test_smart_playlist_name(
    #[case] name: &str,
    #[case] genres: &str,
    #[case] mood: &str,
    #[case] expected: &str,
) {
    let mut harness = Harness::new(no_network);
    let input = SmartPlaylistInput {
        name: name.to_string(),
        genres: genres.to_string(),
        mood: mood.to_string(),
        seed_song_ids: vec!["seed".to_string(), "missing".to_string()],
        ..SmartPlaylistInput::default()
    };

    let output = harness.run(
        Operation::SmartPlaylist(input),
        offline(),
        library_of(&radio_library()),
    );

    assert_eq!(output.playlists.len(), 1);
    assert_eq!(output.playlists[0].playlist_name, expected);
    assert_eq!(output.songs.len(), 3);
}

#[test]
fn test_enrich_keeps_order_and_adds_genre() {
    let mut harness = Harness::new(|url| {
        url.contains("term=AP+Dhillon")
            .then(|| br#"{"results":[{"primaryGenreName":"Punjabi Pop"}]}"#.to_vec())
    });
    let songs = vec![
        song("a", "Excuses", "AP Dhillon", ""),
        song("b", "Unknown", "Nobody", ""),
        song("c", "C", "D", "Rock"),
    ];

    let output = harness.run(
        Operation::Enrich { songs },
        Settings::default(),
        Library::default(),
    );

    assert_eq!(ids(&output), vec!["a", "b", "c"]);
    let genres: Vec<_> = output.songs.iter().map(|song| song.genre.len()).collect();
    assert_eq!(genres, vec![1, 0, 1]);
    assert_eq!(
        output.songs[0].genre[0].genre_name.as_deref(),
        Some("Punjabi Pop")
    );
}

#[test]
fn test_enrich_many_artists_finishes() {
    let mut harness = Harness::new(no_network);
    let songs: Vec<Song> = (0..200)
        .map(|index| song(&index.to_string(), "Title", &format!("Artist {index}"), ""))
        .collect();

    let output = harness.run(
        Operation::Enrich { songs },
        Settings::default(),
        Library::default(),
    );

    assert_eq!(output.songs.len(), 200);
}

#[test]
fn test_online_responses_are_reused_for_six_hours() {
    let mut harness = Harness::new(|_| Some(br#"{"results":[]}"#.to_vec()));
    let operation = Operation::Enrich {
        songs: vec![song("a", "Title", "Artist", "")],
    };
    let run = |harness: &mut Harness| {
        harness.run(operation.clone(), Settings::default(), Library::default());
        harness.requests.len()
    };

    let first = run(&mut harness);
    let second = run(&mut harness);
    harness.clock.set(NOW + 6 * 3_600);
    let third = run(&mut harness);

    assert_eq!((first, second, third), (2, 2, 4));
}
