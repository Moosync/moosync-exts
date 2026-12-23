use url_parser::{SubsonicQuery, classify_query};

#[test]
fn test_classify_navidrome_and_rest_urls() {
    let server = Some("http://127.0.0.1:45333");
    assert_eq!(
        classify_query("http://127.0.0.1:45333/app/#/song/s123/show", server),
        SubsonicQuery::Song("s123".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:45333/app/#/album/a123/show", server),
        SubsonicQuery::Album("a123".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:45333/#/artist/ar123", server),
        SubsonicQuery::Artist("ar123".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:45333/app/#/playlist/pl123/show", server),
        SubsonicQuery::Playlist("pl123".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:45333/rest/getSong.view?id=s999&f=json", server),
        SubsonicQuery::Song("s999".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:45333/rest/stream?id=s888", server),
        SubsonicQuery::Song("s888".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:45333/rest/getAlbum.view?id=al777", server),
        SubsonicQuery::Album("al777".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:45333/rest/getArtist?id=ar666", server),
        SubsonicQuery::Artist("ar666".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:45333/rest/getPlaylist.view?id=pl555", server),
        SubsonicQuery::Playlist("pl555".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:45333/main.view?id=item444", server),
        SubsonicQuery::GenericItem("item444".into())
    );
}

#[test]
fn test_classify_foreign_and_unsupported_urls() {
    let server = Some("http://127.0.0.1:45333");
    assert_eq!(
        classify_query("http://127.0.0.1:45333/app/#/settings", server),
        SubsonicQuery::UnsupportedServerUrl
    );
    assert_eq!(
        classify_query("http://other.local:45333/app/#/album/123", server),
        SubsonicQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC", server),
        SubsonicQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("spotify:track:4uLU6hMCjMI75M1A2tKUQC", server),
        SubsonicQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC", None),
        SubsonicQuery::ForeignUrl
    );
    assert_eq!(classify_query("rock", server), SubsonicQuery::SearchTerm);
    assert_eq!(classify_query("", server), SubsonicQuery::SearchTerm);
}
