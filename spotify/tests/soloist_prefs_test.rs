use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use soloist_prefs::{
    PREF_KEY_PLAY_BITRATE, PREF_KEY_PLAY_BITRATE_MIGRATED, PREF_KEY_PLAY_BITRATE_NON_METERED,
    SoloistAudioQuality, apply_audio_quality_prefs, update_prefs_content,
};

fn make_temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("moosync_soloist_prefs_{name}_{nanos}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_quality_enum_mappings() {
    assert_eq!(SoloistAudioQuality::Default.as_str(), "default");
    assert_eq!(SoloistAudioQuality::Default.label(), "Default (Spotify)");
    assert_eq!(SoloistAudioQuality::Default.bitrate_enum(), None);

    assert_eq!(SoloistAudioQuality::Normal.as_str(), "normal");
    assert_eq!(SoloistAudioQuality::Normal.label(), "Normal (96 kbps)");
    assert_eq!(SoloistAudioQuality::Normal.bitrate_enum(), Some(2));

    assert_eq!(SoloistAudioQuality::High.as_str(), "high");
    assert_eq!(SoloistAudioQuality::High.label(), "High (160 kbps)");
    assert_eq!(SoloistAudioQuality::High.bitrate_enum(), Some(3));

    assert_eq!(SoloistAudioQuality::VeryHigh.as_str(), "very_high");
    assert_eq!(SoloistAudioQuality::VeryHigh.label(), "Very High (320 kbps)");
    assert_eq!(SoloistAudioQuality::VeryHigh.bitrate_enum(), Some(4));

    assert_eq!(SoloistAudioQuality::Lossless.as_str(), "lossless");
    assert_eq!(SoloistAudioQuality::Lossless.label(), "Lossless (FLAC)");
    assert_eq!(SoloistAudioQuality::Lossless.bitrate_enum(), Some(5));

    assert_eq!(
        SoloistAudioQuality::from_str_or_default("lossless"),
        SoloistAudioQuality::Lossless
    );
    assert_eq!(
        SoloistAudioQuality::from_str_or_default("unknown"),
        SoloistAudioQuality::Default
    );
    assert_eq!(
        SoloistAudioQuality::from_str_or_default(""),
        SoloistAudioQuality::Default
    );
}

#[test]
fn test_update_prefs_content_insert_update_and_preserve() {
    let existing = "audio.normalize_v2=true\nui.hardware_acceleration=false\n";
    let updated = update_prefs_content(existing, SoloistAudioQuality::VeryHigh, false).unwrap();
    let expected = format!(
        "audio.normalize_v2=true\nui.hardware_acceleration=false\n{PREF_KEY_PLAY_BITRATE}=4\n{PREF_KEY_PLAY_BITRATE_NON_METERED}=4\n{PREF_KEY_PLAY_BITRATE_MIGRATED}=true\n"
    );
    assert_eq!(updated, expected);

    assert_eq!(
        update_prefs_content(&updated, SoloistAudioQuality::VeryHigh, false),
        None
    );

    let replaced = update_prefs_content(&updated, SoloistAudioQuality::Lossless, false).unwrap();
    assert_eq!(
        replaced,
        format!(
            "audio.normalize_v2=true\nui.hardware_acceleration=false\n{PREF_KEY_PLAY_BITRATE}=5\n{PREF_KEY_PLAY_BITRATE_NON_METERED}=5\n{PREF_KEY_PLAY_BITRATE_MIGRATED}=true\n"
        )
    );
    assert_eq!(
        replaced.matches(PREF_KEY_PLAY_BITRATE_NON_METERED).count(),
        1
    );
}

#[test]
fn test_update_prefs_content_default_behavior() {
    let with_quality = format!(
        "audio.normalize_v2=true\n{PREF_KEY_PLAY_BITRATE}=5\n{PREF_KEY_PLAY_BITRATE_NON_METERED}=5\n{PREF_KEY_PLAY_BITRATE_MIGRATED}=true\n"
    );
    assert_eq!(
        update_prefs_content(&with_quality, SoloistAudioQuality::Default, false),
        None
    );

    let cleared = update_prefs_content(&with_quality, SoloistAudioQuality::Default, true).unwrap();
    assert_eq!(cleared, "audio.normalize_v2=true\n");
    assert_eq!(
        update_prefs_content(&cleared, SoloistAudioQuality::Default, true),
        None
    );

    let only_quality = format!(
        "{PREF_KEY_PLAY_BITRATE}=4\n{PREF_KEY_PLAY_BITRATE_NON_METERED}=4\n{PREF_KEY_PLAY_BITRATE_MIGRATED}=true\n"
    );
    assert_eq!(
        update_prefs_content(&only_quality, SoloistAudioQuality::Default, true),
        Some(String::new())
    );
}

#[test]
fn test_apply_audio_quality_prefs_writes_global_and_user_dirs_only() {
    let data_dir = make_temp_dir("apply");
    let user_dir = data_dir.join("settings").join("Users").join("alice-user");
    let hidden_dir = data_dir.join("settings").join("Users").join(".hidden");
    let stray_file = data_dir.join("settings").join("Users").join("not_a_dir");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&hidden_dir).unwrap();
    fs::write(&stray_file, "ignore").unwrap();
    fs::write(user_dir.join("prefs"), "audio.crossfade_v2=true\n").unwrap();

    let updated = apply_audio_quality_prefs(&data_dir, SoloistAudioQuality::Default, false).unwrap();
    assert_eq!(updated, 0);
    assert!(!data_dir.join("settings").join("prefs").exists());

    let updated = apply_audio_quality_prefs(&data_dir, SoloistAudioQuality::High, false).unwrap();
    assert_eq!(updated, 2);

    let global_content = fs::read_to_string(data_dir.join("settings").join("prefs")).unwrap();
    assert!(global_content.contains(&format!("{PREF_KEY_PLAY_BITRATE}=3")));
    assert!(global_content.contains(&format!("{PREF_KEY_PLAY_BITRATE_NON_METERED}=3")));
    assert!(global_content.contains(&format!("{PREF_KEY_PLAY_BITRATE_MIGRATED}=true")));

    let user_content = fs::read_to_string(user_dir.join("prefs")).unwrap();
    assert!(user_content.starts_with("audio.crossfade_v2=true\n"));
    assert!(user_content.contains(&format!("{PREF_KEY_PLAY_BITRATE}=3")));
    assert!(!hidden_dir.join("prefs").exists());

    let root_files: Vec<_> = fs::read_dir(&data_dir)
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .collect();
    assert!(root_files.is_empty());

    let cleared = apply_audio_quality_prefs(&data_dir, SoloistAudioQuality::Default, true).unwrap();
    assert_eq!(cleared, 2);
    assert_eq!(
        fs::read_to_string(data_dir.join("settings").join("prefs")).unwrap(),
        ""
    );
    assert_eq!(
        fs::read_to_string(user_dir.join("prefs")).unwrap(),
        "audio.crossfade_v2=true\n"
    );

    let _ = fs::remove_dir_all(&data_dir);
}
