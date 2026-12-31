use crate::engine::{
    clustering::{BlendOverride, ProfileBlender},
    config::{EngineMode, LanguageMode, TasteConfig, VibePreference},
    context::EnergyVibe,
    features::TrackMetadata,
    profiles::{ListeningEvent, PlaybackOrigin, TasteProfileStore},
    ranker::{CandidateSource, CandidateTrack, rank_and_select},
};

fn make_track(id: &str, title: &str, artist: &str, tags: &[&str], language: &str) -> TrackMetadata {
    TrackMetadata {
        id: id.to_string(),
        title: title.to_string(),
        artists: vec![artist.to_string()],
        album: None,
        genres: Vec::new(),
        tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
        year: Some(2023),
        duration_secs: Some(200.0),
        language: Some(language.to_string()),
        recording_mbid: None,
        artist_mbid: None,
        acoustic: None,
        collaborative_score: 0.5,
        is_local: false,
        local_path: None,
        cover_url: None,
    }
}

#[test]
fn test_rank_and_select_balances_multi_language_mix() {
    let now = 1_704_535_200_i64;
    let events = vec![
        ListeningEvent {
            track: make_track("h1", "Seed En", "Seed A", &["pop", "dance"], "en"),
            started_at_secs: now - 3_600,
            listened_secs: 200.0,
            completed: true,
            skipped: false,
            replayed: false,
            origin: PlaybackOrigin::Unknown,
        },
        ListeningEvent {
            track: make_track("h2", "Seed Hi", "Seed B", &["bollywood", "dance"], "hi"),
            started_at_secs: now - 7_200,
            listened_secs: 200.0,
            completed: true,
            skipped: false,
            replayed: false,
            origin: PlaybackOrigin::Unknown,
        },
    ];
    let config = TasteConfig {
        language_mode: LanguageMode::LanguageMix,
        preferred_languages: vec!["en".to_string(), "hi".to_string()],
        vibe_preference: VibePreference::Upbeat,
        cluster_count: 2,
        exploration_ratio: 0.6,
        ..TasteConfig::default()
    };
    let store = TasteProfileStore::build_from_history(&events, &[], &config, now);
    let blended = ProfileBlender::blend_and_cluster(&store, &config, now, None);
    let candidates = vec![
        CandidateTrack {
            metadata: make_track("c1", "En One", "New A", &["pop", "dance"], "en"),
            source: CandidateSource::ListenBrainzSimilarRecording,
            collaborative_score: 0.8,
        },
        CandidateTrack {
            metadata: make_track("c2", "En Two", "New B", &["pop", "dance"], "en"),
            source: CandidateSource::ListenBrainzSimilarRecording,
            collaborative_score: 0.8,
        },
        CandidateTrack {
            metadata: make_track("c3", "Hi One", "New C", &["bollywood", "dance"], "hi"),
            source: CandidateSource::ListenBrainzSimilarArtist,
            collaborative_score: 0.8,
        },
        CandidateTrack {
            metadata: make_track("c4", "Hi Two", "New D", &["bollywood", "dance"], "hi"),
            source: CandidateSource::ListenBrainzSimilarArtist,
            collaborative_score: 0.8,
        },
    ];

    let ranked = rank_and_select(candidates, &blended, &store, EngineMode::AudioMl, 4);
    let english_count = ranked
        .iter()
        .filter(|item| item.metadata.resolved_language() == "en")
        .count();
    let hindi_count = ranked
        .iter()
        .filter(|item| item.metadata.resolved_language() == "hi")
        .count();

    assert_eq!(ranked.len(), 4);
    assert_eq!(english_count, 2);
    assert_eq!(hindi_count, 2);
}

#[test]
fn test_rank_and_select_deduplicates_and_avoids_skipped_vibe() {
    let now = 1_704_535_200_i64;
    let events = vec![
        ListeningEvent {
            track: make_track("like", "Sunrise", "Happy Band", &["indie", "pop"], "en"),
            started_at_secs: now - 3_600,
            listened_secs: 200.0,
            completed: true,
            skipped: false,
            replayed: false,
            origin: PlaybackOrigin::Unknown,
        },
        ListeningEvent {
            track: make_track("skip", "Scream", "Metal Band", &["metal", "thrash"], "en"),
            started_at_secs: now - 1_800,
            listened_secs: 5.0,
            completed: false,
            skipped: true,
            replayed: false,
            origin: PlaybackOrigin::Unknown,
        },
    ];
    let config = TasteConfig {
        engine_mode: EngineMode::MetadataLite,
        ..TasteConfig::default()
    };
    let store = TasteProfileStore::build_from_history(&events, &[], &config, now);
    let blended = ProfileBlender::blend_and_cluster(&store, &config, now, None);
    let candidates = vec![
        CandidateTrack {
            metadata: make_track("c1", "Heavy", "Other Metal", &["metal", "thrash"], "en"),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.5,
        },
        CandidateTrack {
            metadata: make_track("c2", "Bright Day", "Fresh Indie", &["indie", "pop"], "en"),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.5,
        },
        CandidateTrack {
            metadata: make_track("c3", "Bright Day", "Fresh Indie", &["indie", "pop"], "en"),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.5,
        },
    ];

    let ranked = rank_and_select(candidates, &blended, &store, EngineMode::MetadataLite, 5);

    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0].metadata.title, "Bright Day");
    assert!(ranked[0].reason.contains("Cluster"));
}

#[test]
fn test_rank_and_select_strict_seed_coherence_filters_language_outliers() {
    let now = 1_704_535_200_i64;
    let events = vec![ListeningEvent {
        track: make_track("g1", "English Hit", "Pop Star", &["pop"], "en"),
        started_at_secs: now - 3_600,
        listened_secs: 200.0,
        completed: true,
        skipped: false,
        replayed: false,
        origin: PlaybackOrigin::Unknown,
    }];
    let config = TasteConfig {
        engine_mode: EngineMode::AudioMl,
        ..TasteConfig::default()
    };
    let store = TasteProfileStore::build_from_history(&events, &[], &config, now);
    let seed_hi = make_track("s1", "Tum Se Tum Tak", "Niyam", &["indian pop"], "hi");
    let seed_pa = make_track("s2", "Parshawan", "Harhnoor", &["punjabi"], "pa");
    let override_cfg = BlendOverride {
        seed_tracks: vec![seed_hi, seed_pa],
        seed_dominance: Some(0.80),
        ..BlendOverride::default()
    };
    let blended = ProfileBlender::blend_and_cluster(&store, &config, now, Some(override_cfg));
    let mut candidates = Vec::new();
    for idx in 0..6 {
        candidates.push(CandidateTrack {
            metadata: make_track(
                &format!("hi_{idx}"),
                &format!("Hindi Song {idx}"),
                &format!("Hindi Artist {idx}"),
                &["indian pop"],
                "hi",
            ),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.45,
        });
    }
    candidates.push(CandidateTrack {
        metadata: make_track(
            "en_outlier",
            "Mad at Disney",
            "salem ilese",
            &["pop"],
            "en",
        ),
        source: CandidateSource::LocalLibrary,
        collaborative_score: 0.65,
    });

    let ranked = rank_and_select(candidates, &blended, &store, EngineMode::AudioMl, 6);

    assert!(blended.strict_seed_coherence);
    assert!(ranked.iter().all(|item| item.metadata.resolved_language() != "en"));
}

#[test]
fn test_rank_and_select_upbeat_seed_excludes_slow_ballads_and_deduplicates_feat_variants() {
    let now = 1_704_535_200_i64;
    let track = |id: &str, title: &str, artists: &[&str], genres: &[&str]| TrackMetadata {
        id: id.to_string(),
        title: title.to_string(),
        artists: artists.iter().map(|a| (*a).to_string()).collect(),
        album: None,
        genres: genres.iter().map(|g| (*g).to_string()).collect(),
        tags: Vec::new(),
        year: Some(2023),
        duration_secs: Some(200.0),
        language: None,
        recording_mbid: None,
        artist_mbid: None,
        acoustic: None,
        collaborative_score: 0.5,
        is_local: false,
        local_path: None,
        cover_url: None,
    };
    let seed = track(
        "pokito",
        "POKITO",
        &["Diljit Dosanjh", "Daddy Yankee"],
        &["Urbano latino"],
    );
    let events = vec![ListeningEvent {
        track: seed.clone(),
        started_at_secs: now - 3_600,
        listened_secs: 200.0,
        completed: true,
        skipped: false,
        replayed: false,
        origin: PlaybackOrigin::Unknown,
    }];
    let config = TasteConfig {
        engine_mode: EngineMode::AudioMl,
        ..TasteConfig::default()
    };
    let store = TasteProfileStore::build_from_history(&events, &[], &config, now);
    let override_cfg = BlendOverride {
        seed_tracks: vec![seed],
        seed_dominance: Some(0.80),
        ..BlendOverride::default()
    };
    let blended = ProfileBlender::blend_and_cluster(&store, &config, now, Some(override_cfg));
    let candidates = vec![
        CandidateTrack {
            metadata: track("dtmf", "DtMF", &["Bad Bunny"], &["Urbano latino"]),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.45,
        },
        CandidateTrack {
            metadata: track("acapulco", "Acapulco", &["Jason Derulo"], &["Dance", "Pop"]),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.45,
        },
        CandidateTrack {
            metadata: track("wake", "Wake Me Up", &["Avicii"], &["Dance"]),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.45,
        },
        CandidateTrack {
            metadata: track("brown", "Brown Munde", &["AP Dhillon"], &["Punjabi"]),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.45,
        },
        CandidateTrack {
            metadata: track("beauty", "Beauty And A Beat", &["Justin Bieber"], &["Pop"]),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.45,
        },
        CandidateTrack {
            metadata: track("hulara", "Hulara", &["J Star"], &["Hip-Hop/Rap"]),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.45,
        },
        CandidateTrack {
            metadata: track(
                "bd_feat",
                "Bombay Dreams (feat. Kavita Seth)",
                &["KSHMR", "Lost Stories", "Kavita Seth"],
                &["Dance"],
            ),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.45,
        },
        CandidateTrack {
            metadata: track(
                "bd_plain",
                "Bombay Dreams",
                &["KSHMR", "Lost Stories", "Kavita Seth"],
                &["Dance"],
            ),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.45,
        },
        CandidateTrack {
            metadata: track(
                "maula",
                "Maula Maula",
                &["Richa Sharma", "Kunal Ganjawala"],
                &[],
            ),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.45,
        },
        CandidateTrack {
            metadata: track("jelly", "I Am Not Okay", &["Jelly Roll"], &["Country"]),
            source: CandidateSource::LocalLibrary,
            collaborative_score: 0.45,
        },
    ];

    let ranked = rank_and_select(candidates, &blended, &store, EngineMode::AudioMl, 7);
    let titles: Vec<&str> = ranked.iter().map(|r| r.metadata.title.as_str()).collect();
    let bombay_count = titles
        .iter()
        .filter(|t| t.starts_with("Bombay Dreams"))
        .count();

    assert_eq!(blended.target_vibe, EnergyVibe::Upbeat);
    assert!(blended.target_language_ratios.contains_key("es"));
    assert!(blended.target_language_ratios.contains_key("pa"));
    assert!(!titles.contains(&"Maula Maula"));
    assert!(!titles.contains(&"I Am Not Okay"));
    assert!(bombay_count <= 1);
    assert!(titles.contains(&"DtMF"));
}
