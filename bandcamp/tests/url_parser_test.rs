use url_parser_lib::{BandcampQuery, classify_query, extract_identity_cookie};

#[test]
fn test_classify_track_url() {
    let res = classify_query("https://myartist.bandcamp.com/track/cool-song?from=search");
    assert_eq!(
        res,
        BandcampQuery::TrackUrl("https://myartist.bandcamp.com/track/cool-song".to_string())
    );
}

#[test]
fn test_classify_album_url() {
    let res = classify_query("https://myartist.bandcamp.com/album/cool-album");
    assert_eq!(
        res,
        BandcampQuery::AlbumUrl("https://myartist.bandcamp.com/album/cool-album".to_string())
    );
}

#[test]
fn test_classify_artist_and_fan_and_foreign_urls() {
    let artist = classify_query("https://myartist.bandcamp.com/music");
    let fan = classify_query("https://bandcamp.com/somefan");
    let discover = classify_query("https://bandcamp.com/discover/electronic");
    let foreign = classify_query("https://open.spotify.com/track/12345");
    let term = classify_query("boards of canada");

    assert_eq!(
        artist,
        BandcampQuery::ArtistUrl("https://myartist.bandcamp.com/music".to_string())
    );
    assert_eq!(
        fan,
        BandcampQuery::FanUrl("https://bandcamp.com/somefan".to_string())
    );
    assert_eq!(discover, BandcampQuery::ForeignUrl);
    assert_eq!(foreign, BandcampQuery::ForeignUrl);
    assert_eq!(term, BandcampQuery::SearchTerm);
}

#[test]
fn test_extract_identity_cookie() {
    assert_eq!(
        extract_identity_cookie("identity=abc123; client_id=xyz"),
        Some("abc123".to_string())
    );
    assert_eq!(
        extract_identity_cookie("7%09tokenvalue"),
        Some("7%09tokenvalue".to_string())
    );
    assert_eq!(extract_identity_cookie("   "), None);
    assert_eq!(extract_identity_cookie("other=foo; bar=baz"), None);
}
