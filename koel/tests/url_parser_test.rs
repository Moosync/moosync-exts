use url_parser::{KoelQuery, classify_query};

#[test]
fn test_classify_koel_hash_and_api_urls() {
    let server = "http://localhost:8000";
    assert_eq!(
        classify_query("http://localhost:8000/#/songs/abc-123", server),
        KoelQuery::Song("abc-123".into())
    );
    assert_eq!(
        classify_query("http://localhost:8000/#/song/abc-123?t=1", server),
        KoelQuery::Song("abc-123".into())
    );
    assert_eq!(
        classify_query("http://localhost:8000/play/abc-123?t=tok", server),
        KoelQuery::Song("abc-123".into())
    );
    assert_eq!(
        classify_query("http://localhost:8000/api/songs/abc-123", server),
        KoelQuery::Song("abc-123".into())
    );
    assert_eq!(
        classify_query("http://localhost:8000/#/albums/42", server),
        KoelQuery::Album("42".into())
    );
    assert_eq!(
        classify_query("http://localhost:8000/api/albums/42", server),
        KoelQuery::Album("42".into())
    );
    assert_eq!(
        classify_query("http://localhost:8000/#/artists/99", server),
        KoelQuery::Artist("99".into())
    );
    assert_eq!(
        classify_query("http://localhost:8000/#/playlists/pl-77", server),
        KoelQuery::Playlist("pl-77".into())
    );
    assert_eq!(
        classify_query("http://localhost:8000/api/playlists/pl-77/songs", server),
        KoelQuery::Playlist("pl-77".into())
    );
}

#[test]
fn test_classify_foreign_and_unsupported_urls() {
    let server = "http://music.example.com";
    assert_eq!(
        classify_query("http://music.example.com/#/home", server),
        KoelQuery::UnsupportedKoelUrl
    );
    assert_eq!(
        classify_query("http://other.example.com/#/songs/123", server),
        KoelQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("http://music.example.com:9000/#/songs/123", server),
        KoelQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC", server),
        KoelQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("spotify:track:4uLU6hMCjMI75M1A2tKUQC", server),
        KoelQuery::ForeignUrl
    );
    assert_eq!(classify_query("Moosync", server), KoelQuery::SearchTerm);
    assert_eq!(classify_query("", server), KoelQuery::SearchTerm);
}
