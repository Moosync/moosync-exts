use url_parser_lib::{TidalQuery, TidalTarget, classify_query};

#[test]
fn test_classify_tidal_urls() {
    assert_eq!(
        classify_query("https://tidal.com/browse/track/123456789"),
        TidalQuery::Target(TidalTarget::Track(123456789))
    );
    assert_eq!(
        classify_query("https://listen.tidal.com/album/987654"),
        TidalQuery::Target(TidalTarget::Album(987654))
    );
    assert_eq!(
        classify_query("https://tidal.com/artist/4242"),
        TidalQuery::Target(TidalTarget::Artist(4242))
    );
    assert_eq!(
        classify_query("https://tidal.com/browse/playlist/abcd-1234-efgh"),
        TidalQuery::Target(TidalTarget::Playlist("abcd-1234-efgh".to_string()))
    );
    assert_eq!(
        classify_query("https://open.spotify.com/track/123"),
        TidalQuery::ForeignUrl
    );
    assert_eq!(classify_query("daft punk discovery"), TidalQuery::SearchTerm);
}
