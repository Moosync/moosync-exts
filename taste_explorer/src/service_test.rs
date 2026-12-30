use std::rc::Rc;

use rstest::rstest;
use songs_proto::moosync::types::{Artist, Genre, InnerSong, ListeningHistoryEntry, Song, SongType};

use crate::{
    engine::config::{EngineMode, LanguageMode, VibePreference},
    playlists::TASTE_MIX_PREFIX,
    runtime::{Clock, HttpQueue, Step, TaskRunner},
    service::{Library, Operation, Output, RecommendationService, Settings, SmartPlaylistInput},
};

const NOW: i64 = 1_767_100_000;

type Responses = fn(&str) -> Option<Vec<u8>>;

struct Harness {
    clock: Clock,
    service: Rc<RecommendationService>,
    tasks: TaskRunner<Output>,
    respond: Responses,
    epoch: u64,
    requests: Vec<String>,
}

impl Harness {
    fn new(respond: Responses) -> Self {
        let clock = Clock::default();
        clock.set(NOW);
        let http = HttpQueue::default();
        Self {
            service: Rc::new(RecommendationService::new(http.clone(), clock.clone())),
            tasks: TaskRunner::new(http, clock.clone(), 1),
            clock,
            respond,
            epoch: 0,
            requests: Vec::new(),
        }
    }

    fn spawn(&mut self, operation: Operation, settings: Settings, library: Library) -> u64 {
        let service = Rc::clone(&self.service);
        let epoch = self.epoch;
        self.tasks
            .spawn(async move { service.run(operation, settings, library, epoch).await })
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
    Library::new(Vec::new(), &[], &[], songs, &[])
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
    let library = Library::new(Vec::new(), &[], &saved, &all, &[]);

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
    let library = Library::new(history, &[], &[], &songs, &[]);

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

#[test]
fn test_mix_is_cached_until_it_expires() {
    let mut harness = Harness::new(no_network);
    let operation = mix("taste_afternoon_focus");
    let generated = harness.run(operation.clone(), offline(), library_of(&radio_library()));

    let fresh = harness.service.answer_from_cache(&operation, &offline());
    harness.clock.set(NOW + 300);
    let expired = harness.service.answer_from_cache(&operation, &offline());

    assert_eq!(fresh, Some(generated));
    assert_eq!(expired, None);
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
