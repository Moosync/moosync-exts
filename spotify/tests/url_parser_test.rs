use url_parser::{ParsedSpotifyUrl, QueryKind, classify_query};

#[test]
fn test_classify_spotify_urls() {
    assert_eq!(
        classify_query("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?si=abc123"),
        QueryKind::Spotify(ParsedSpotifyUrl::Track("4uLU6hMCjMI75M1A2tKUQC".into()))
    );
    assert_eq!(
        classify_query("https://open.spotify.com/intl-en/album/4C4LvbYS0pxXLW5sGD9EK5/"),
        QueryKind::Spotify(ParsedSpotifyUrl::Album("4C4LvbYS0pxXLW5sGD9EK5".into()))
    );
    assert_eq!(
        classify_query("https://open.spotify.com/embed/artist/0gxyHStUsqpMadRV0Di1Qt"),
        QueryKind::Spotify(ParsedSpotifyUrl::Artist("0gxyHStUsqpMadRV0Di1Qt".into()))
    );
    assert_eq!(
        classify_query("https://play.spotify.com/playlist/37i9dQZF1E8UJ1xRHXd2z2?si=xyz"),
        QueryKind::Spotify(ParsedSpotifyUrl::Playlist("37i9dQZF1E8UJ1xRHXd2z2".into()))
    );
    assert_eq!(
        classify_query("https://open.spotify.com/user/spotify/playlist/37i9dQZF1DXcBWIGoYBM5M"),
        QueryKind::Spotify(ParsedSpotifyUrl::Playlist("37i9dQZF1DXcBWIGoYBM5M".into()))
    );
    assert_eq!(
        classify_query("<https://open.spotify.com/intl-fr/embed/track/4uLU6hMCjMI75M1A2tKUQC>"),
        QueryKind::Spotify(ParsedSpotifyUrl::Track("4uLU6hMCjMI75M1A2tKUQC".into()))
    );
}

#[test]
fn test_classify_spotify_uris_and_short_links() {
    assert_eq!(
        classify_query("spotify:track:4uLU6hMCjMI75M1A2tKUQC"),
        QueryKind::Spotify(ParsedSpotifyUrl::Track("4uLU6hMCjMI75M1A2tKUQC".into()))
    );
    assert_eq!(
        classify_query("spotify:album:4C4LvbYS0pxXLW5sGD9EK5"),
        QueryKind::Spotify(ParsedSpotifyUrl::Album("4C4LvbYS0pxXLW5sGD9EK5".into()))
    );
    assert_eq!(
        classify_query("spotify:artist:0gxyHStUsqpMadRV0Di1Qt"),
        QueryKind::Spotify(ParsedSpotifyUrl::Artist("0gxyHStUsqpMadRV0Di1Qt".into()))
    );
    assert_eq!(
        classify_query("spotify:playlist:37i9dQZF1E8UJ1xRHXd2z2"),
        QueryKind::Spotify(ParsedSpotifyUrl::Playlist("37i9dQZF1E8UJ1xRHXd2z2".into()))
    );
    assert_eq!(
        classify_query("spotify:user:spotify:playlist:37i9dQZF1DXcBWIGoYBM5M"),
        QueryKind::Spotify(ParsedSpotifyUrl::Playlist("37i9dQZF1DXcBWIGoYBM5M".into()))
    );
    assert_eq!(
        classify_query("https://spotify.link/AbCdEf123"),
        QueryKind::Spotify(ParsedSpotifyUrl::ShortLink(
            "https://spotify.link/AbCdEf123".into()
        ))
    );
    assert_eq!(
        classify_query("https://spoti.fi/3xyz"),
        QueryKind::Spotify(ParsedSpotifyUrl::ShortLink("https://spoti.fi/3xyz".into()))
    );
}

#[test]
fn test_classify_foreign_and_unsupported_urls() {
    assert_eq!(
        classify_query("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
        QueryKind::ForeignUrl
    );
    assert_eq!(
        classify_query("https://soundcloud.com/artist/track"),
        QueryKind::ForeignUrl
    );
    assert_eq!(
        classify_query("https://music.apple.com/us/album/foo/123"),
        QueryKind::ForeignUrl
    );
    assert_eq!(
        classify_query("https://open.spotify.com/preferences"),
        QueryKind::UnsupportedSpotifyUrl
    );
    assert_eq!(
        classify_query("https://open.spotify.com/episode/123456"),
        QueryKind::UnsupportedSpotifyUrl
    );
    assert_eq!(classify_query("Rick Astley"), QueryKind::SearchTerm);
    assert_eq!(classify_query(""), QueryKind::SearchTerm);
}
