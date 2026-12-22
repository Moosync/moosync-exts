use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const PREF_KEY_PLAY_BITRATE: &str = "audio.play_bitrate_enumeration";
pub const PREF_KEY_PLAY_BITRATE_NON_METERED: &str = "audio.play_bitrate_non_metered_enumeration";
pub const PREF_KEY_PLAY_BITRATE_MIGRATED: &str = "audio.play_bitrate_non_metered_migrated";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SoloistAudioQuality {
    #[default]
    Default,
    Normal,
    High,
    VeryHigh,
    Lossless,
}

impl SoloistAudioQuality {
    pub const ALL: &[Self] = &[
        Self::Default,
        Self::Normal,
        Self::High,
        Self::VeryHigh,
        Self::Lossless,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Normal => "normal",
            Self::High => "high",
            Self::VeryHigh => "very_high",
            Self::Lossless => "lossless",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default (Spotify)",
            Self::Normal => "Normal (96 kbps)",
            Self::High => "High (160 kbps)",
            Self::VeryHigh => "Very High (320 kbps)",
            Self::Lossless => "Lossless (FLAC)",
        }
    }

    pub fn bitrate_enum(self) -> Option<u8> {
        match self {
            Self::Default => None,
            Self::Normal => Some(2),
            Self::High => Some(3),
            Self::VeryHigh => Some(4),
            Self::Lossless => Some(5),
        }
    }

    pub fn from_str_or_default(value: &str) -> Self {
        match value {
            "normal" => Self::Normal,
            "high" => Self::High,
            "very_high" => Self::VeryHigh,
            "lossless" => Self::Lossless,
            _ => Self::Default,
        }
    }
}

fn is_managed_quality_key(line: &str) -> bool {
    let Some((key, _)) = line.split_once('=') else {
        return false;
    };
    matches!(
        key.trim(),
        PREF_KEY_PLAY_BITRATE | PREF_KEY_PLAY_BITRATE_NON_METERED | PREF_KEY_PLAY_BITRATE_MIGRATED
    )
}

pub fn update_prefs_content(
    existing: &str,
    quality: SoloistAudioQuality,
    clear_on_default: bool,
) -> Option<String> {
    let Some(level) = quality.bitrate_enum() else {
        if !clear_on_default {
            return None;
        }
        let mut removed = false;
        let remaining: Vec<&str> = existing
            .lines()
            .filter(|line| {
                let managed = is_managed_quality_key(line);
                if managed {
                    removed = true;
                }
                !managed
            })
            .collect();
        if !removed {
            return None;
        }
        if remaining.is_empty() {
            return Some(String::new());
        }
        return Some(format!("{}\n", remaining.join("\n")));
    };

    let mut lines: Vec<String> = existing
        .lines()
        .filter(|line| !is_managed_quality_key(line))
        .map(str::to_string)
        .collect();
    lines.push(format!("{PREF_KEY_PLAY_BITRATE}={level}"));
    lines.push(format!("{PREF_KEY_PLAY_BITRATE_NON_METERED}={level}"));
    lines.push(format!("{PREF_KEY_PLAY_BITRATE_MIGRATED}=true"));

    let updated = format!("{}\n", lines.join("\n"));
    if updated == existing {
        None
    } else {
        Some(updated)
    }
}

fn collect_target_prefs_files(data_dir: &Path, create_global: bool) -> io::Result<Vec<PathBuf>> {
    let settings_dir = data_dir.join("settings");
    let global_prefs = settings_dir.join("prefs");
    let mut targets = Vec::new();

    if create_global {
        fs::create_dir_all(&settings_dir)?;
        targets.push(global_prefs);
    } else if global_prefs.is_file() {
        targets.push(global_prefs);
    }

    let users_dir = settings_dir.join("Users");
    let Ok(entries) = fs::read_dir(&users_dir) else {
        return Ok(targets);
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        if file_name.to_string_lossy().starts_with('.') {
            continue;
        }
        let user_path = entry.path();
        if !user_path.is_dir() {
            continue;
        }
        let user_prefs = user_path.join("prefs");
        if create_global || user_prefs.is_file() {
            targets.push(user_prefs);
        }
    }

    Ok(targets)
}

fn write_file_atomic(path: &Path, content: &str) -> io::Result<()> {
    let tmp_path = path.with_extension("tmp");
    if let Err(err) = fs::write(&tmp_path, content) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

pub fn apply_audio_quality_prefs(
    data_dir: &Path,
    quality: SoloistAudioQuality,
    clear_on_default: bool,
) -> io::Result<usize> {
    if quality == SoloistAudioQuality::Default && !clear_on_default {
        return Ok(0);
    }

    let create_global = quality != SoloistAudioQuality::Default;
    let targets = collect_target_prefs_files(data_dir, create_global)?;
    let mut updated_count = 0;

    for target in targets {
        let existing = match fs::read_to_string(&target) {
            Ok(content) => content,
            Err(err) if err.kind() == io::ErrorKind::NotFound && create_global => String::new(),
            Err(err) => return Err(err),
        };
        if let Some(updated) = update_prefs_content(&existing, quality, clear_on_default) {
            write_file_atomic(&target, &updated)?;
            updated_count += 1;
        }
    }

    Ok(updated_count)
}
