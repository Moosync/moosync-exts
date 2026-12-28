//! Discord Rich Presence activity payload formatting.

use moosync_edk::{
    api::unix_timestamp,
    types::{PlayerState, Song, SongType},
};
use serde::Serialize;

use crate::cover_art::{fetch_local_cover_art, upload_local_cover_art};

#[derive(Serialize)]
pub struct ActivityButton {
    pub label: String,
    pub url: String,
}

#[derive(Serialize)]
pub struct Timestamps {
    pub start: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
}

#[derive(Serialize)]
pub struct Assets {
    pub large_image: String,
    pub large_text: String,
    pub small_image: String,
    pub small_text: String,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamps: Option<Timestamps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assets: Option<Assets>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buttons: Option<Vec<ActivityButton>>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub activity_type: Option<u8>,
    #[serde(rename = "status_display_type", skip_serializing_if = "Option::is_none")]
    pub status_display_type: Option<u8>,
    pub instance: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetActivityRequest {
    pub activity: Activity,
    pub pid: u64,
}

fn truncate_128(s: String) -> String {
    if s.chars().count() <= 128 {
        s
    } else {
        let mut out: String = s.chars().take(125).collect();
        out.push_str("...");
        out
    }
}

pub fn build_activity(song: Song, status: PlayerState, elapsed_secs: u64) -> Activity {
    let song_inner = song.song.as_ref();
    let artists_str = song
        .artists
        .iter()
        .filter_map(|a| a.artist_name.as_deref())
        .collect::<Vec<_>>()
        .join(", ");
    let album_name = song
        .album
        .as_ref()
        .and_then(|a| a.album_name.as_deref());

    let state = truncate_128(format!("{artists_str} - {}", album_name.unwrap_or("Misc")));
    let title = song_inner.and_then(|s| s.title.as_deref()).unwrap_or("");
    let details = truncate_128(format!(
        "{title} {}",
        if matches!(status, PlayerState::Paused) {
            "(Paused)"
        } else {
            ""
        }
    ));

    let start = unix_timestamp().unwrap_or(0).saturating_sub(elapsed_secs);

    let mut buttons = Vec::new();
    if let Some(inner) = song_inner {
        if let Some(ref playback_url) = inner.playback_url
            && inner.r#type == SongType::Url as i32
            && inner.id.as_deref().is_some_and(|id| id.contains("youtube"))
        {
            buttons.push(ActivityButton {
                label: "Show on YouTube".into(),
                url: format!("https://www.youtube.com/watch?v={}", playback_url.url),
            });
        }
        if inner.r#type == SongType::Spotify as i32
            && let Some(raw_url) = inner.url.as_deref()
        {
            let track_id = raw_url.strip_prefix("spotify:track:").unwrap_or(raw_url);
            buttons.push(ActivityButton {
                label: "Show on Spotify".into(),
                url: format!("https://open.spotify.com/track/{track_id}"),
            });
        }
    }

    let is_local = song_inner.is_some_and(|s| s.r#type == SongType::Local as i32);
    let large_image = song_inner
        .and_then(|s| {
            s.song_cover_path_high
                .as_deref()
                .or(s.song_cover_path_low.as_deref())
        })
        .or_else(|| {
            song.album.as_ref().and_then(|a| {
                a.album_coverpath_high
                    .as_deref()
                    .or(a.album_coverpath_low.as_deref())
            })
        })
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
        .map(ToString::to_string)
        .or_else(|| {
            is_local
                .then(|| upload_local_cover_art(&song).or_else(|| fetch_local_cover_art(&song)))
                .flatten()
        })
        .unwrap_or_else(|| "logo_border".to_string());

    let large_text = album_name
        .filter(|s| !s.is_empty())
        .unwrap_or("Moosync")
        .to_string();

    Activity {
        state: Some(state),
        details: Some(details),
        timestamps: Some(Timestamps { start, end: None }),
        assets: Some(Assets {
            large_image,
            large_text,
            small_image: "logo_circle".into(),
            small_text: "Moosync".into(),
        }),
        buttons: (!buttons.is_empty()).then_some(buttons),
        activity_type: Some(2),
        status_display_type: Some(2),
        instance: true,
    }
}
