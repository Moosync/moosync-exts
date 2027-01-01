use rstest::rstest;
use songs_proto::moosync::types::{Artist, InnerSong, Song, SongType};

use crate::songs::{metadata_to_song, parse_seed_songs, song_to_metadata};

fn local_song(id: &str, title: &str) -> Song {
    Song {
        song: Some(InnerSong {
            id: Some(id.to_string()),
            title: Some(title.to_string()),
            path: Some(format!("/music/{id}.mp3")),
            r#type: SongType::Local as i32,
            ..Default::default()
        }),
        artists: vec![Artist {
            artist_name: Some("The Weeknd".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn test_parse_seed_songs_matches_library_and_synthesizes() {
    let library = vec![song_to_metadata(&local_song("lib-1", "Blinding Lights"))];

    let seeds = parse_seed_songs("blinding, Morni - Chani Nattan", &library);

    assert_eq!(seeds.len(), 2);
    assert_eq!(seeds[0].id, "lib-1");
    assert_eq!(seeds[1].title, "Morni");
    assert_eq!(seeds[1].artists, vec!["Chani Nattan".to_string()]);
}

#[rstest]
#[case(Some("/music/a.mp3"), true)]
#[case(Some("  "), false)]
#[case(None, false)]
fn test_song_is_local_only_with_a_path(#[case] path: Option<&str>, #[case] expected: bool) {
    let mut song = local_song("a", "A");
    song.song.as_mut().unwrap().path = path.map(str::to_string);

    let metadata = song_to_metadata(&song);

    assert_eq!(metadata.is_local, expected);
}

#[test]
fn test_local_song_keeps_id_path_and_type_in_round_trip() {
    let song = local_song("id-ਪੰਜਾਬੀ", "ਗੀਤ 🎵");

    let result = metadata_to_song(&song_to_metadata(&song)).song.unwrap();

    let original = song.song.unwrap();
    assert_eq!(result.id, original.id);
    assert_eq!(result.title, original.title);
    assert_eq!(result.path, original.path);
    assert_eq!(result.r#type, original.r#type);
    assert_eq!(result.extension, None);
}

#[rstest]
#[case("2021-05-01", Some(2021))]
#[case("20", None)]
#[case("年年年", None)]
fn test_year_is_read_from_date(#[case] date: &str, #[case] expected: Option<i32>) {
    let mut song = local_song("a", "A");
    song.song.as_mut().unwrap().date = Some(date.to_string());

    let metadata = song_to_metadata(&song);

    assert_eq!(metadata.year, expected);
}

#[rstest]
#[case(f64::NAN)]
#[case(f64::INFINITY)]
#[case(-1.0)]
fn test_invalid_durations_do_not_panic(#[case] seconds: f64) {
    let mut metadata = song_to_metadata(&local_song("a", "A"));
    metadata.duration_secs = Some(seconds);

    let song = metadata_to_song(&metadata);

    assert!(song.song.unwrap().duration.is_none_or(|value| value.seconds == 0));
}

#[test]
fn test_metadata_to_song_does_not_default_artist_cover_to_song_cover() {
    let mut metadata = song_to_metadata(&local_song("a", "A"));
    metadata.album = Some("After Hours".to_string());
    metadata.cover_url = Some("https://example.com/cover.jpg".to_string());

    let song = metadata_to_song(&metadata);

    assert_eq!(
        song.song.as_ref().and_then(|s| s.song_cover_path_high.as_deref()),
        Some("https://example.com/cover.jpg")
    );
    assert_eq!(
        song.album.as_ref().and_then(|a| a.album_coverpath_high.as_deref()),
        Some("https://example.com/cover.jpg")
    );
    assert_eq!(song.artists.len(), 1);
    assert_eq!(song.artists[0].artist_coverpath, None);
}
