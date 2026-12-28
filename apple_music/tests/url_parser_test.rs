use url_parser::{AppleMusicQuery, AppleMusicUrl, classify_query};

#[test]
fn test_classify_apple_music_urls() {
    assert_eq!(
        classify_query("https://music.apple.com/us/song/billie-jean/269573364"),
        AppleMusicQuery::AppleMusic(AppleMusicUrl::Song("269573364".into()))
    );
    assert_eq!(
        classify_query("https://music.apple.com/us/song/269573364"),
        AppleMusicQuery::AppleMusic(AppleMusicUrl::Song("269573364".into()))
    );
    assert_eq!(
        classify_query("https://music.apple.com/us/album/thriller/269572838?i=269573364"),
        AppleMusicQuery::AppleMusic(AppleMusicUrl::Song("269573364".into()))
    );
    assert_eq!(
        classify_query("https://music.apple.com/us/album/thriller/269572838?ls=1&i=269573364"),
        AppleMusicQuery::AppleMusic(AppleMusicUrl::Song("269573364".into()))
    );
    assert_eq!(
        classify_query("https://music.apple.com/us/music-video/billie-jean/123456"),
        AppleMusicQuery::AppleMusic(AppleMusicUrl::Song("123456".into()))
    );
    assert_eq!(
        classify_query("https://music.apple.com/us/album/thriller/269572838"),
        AppleMusicQuery::AppleMusic(AppleMusicUrl::Album("269572838".into()))
    );
    assert_eq!(
        classify_query("https://beta.music.apple.com/gb/album/269572838"),
        AppleMusicQuery::AppleMusic(AppleMusicUrl::Album("269572838".into()))
    );
    assert_eq!(
        classify_query(
            "https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb"
        ),
        AppleMusicQuery::AppleMusic(AppleMusicUrl::Playlist(
            "pl.f4d106fed2bd41149aaacabb233eb5eb".into()
        ))
    );
    assert_eq!(
        classify_query("https://music.apple.com/us/playlist/pl.u-abcdef12345"),
        AppleMusicQuery::AppleMusic(AppleMusicUrl::Playlist("pl.u-abcdef12345".into()))
    );
    assert_eq!(
        classify_query("https://music.apple.com/us/artist/michael-jackson/32940"),
        AppleMusicQuery::AppleMusic(AppleMusicUrl::Artist("32940".into()))
    );
}

#[test]
fn test_classify_foreign_and_unsupported_urls() {
    assert_eq!(
        classify_query("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"),
        AppleMusicQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("spotify:track:4uLU6hMCjMI75M1A2tKUQC"),
        AppleMusicQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
        AppleMusicQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("https://music.apple.com/us/browse"),
        AppleMusicQuery::UnsupportedAppleUrl
    );
    assert_eq!(
        classify_query("Michael Jackson Billie Jean"),
        AppleMusicQuery::SearchTerm
    );
    assert_eq!(classify_query(""), AppleMusicQuery::SearchTerm);
}
