use url_parser::{RadioQuery, classify_query, derive_stream_title};

#[test]
fn test_classify_radio_browser_urls() {
    assert_eq!(
        classify_query("https://www.radio-browser.info/history/961e8c45-1234-5678-90ab-cdef12345678"),
        RadioQuery::StationUuid("961e8c45-1234-5678-90ab-cdef12345678".into())
    );
    assert_eq!(
        classify_query("https://radio-browser.info/station/961e8c45-1234"),
        RadioQuery::StationUuid("961e8c45-1234".into())
    );
    assert_eq!(
        classify_query("https://de1.api.radio-browser.info/json/stations/byuuid/abc-123"),
        RadioQuery::StationUuid("abc-123".into())
    );
    assert_eq!(
        classify_query("https://www.radio-browser.info/tags/classic%20rock"),
        RadioQuery::Tag("classic rock".into())
    );
    assert_eq!(
        classify_query("https://www.radio-browser.info/search?tag=jazz&limit=50"),
        RadioQuery::Tag("jazz".into())
    );
    assert_eq!(
        classify_query("https://www.radio-browser.info/about"),
        RadioQuery::ForeignUrl
    );
}

#[test]
fn test_classify_stream_and_foreign_urls() {
    assert_eq!(
        classify_query("https://ice1.somafm.com/groovesalad-128-mp3.mp3"),
        RadioQuery::StreamUrl("https://ice1.somafm.com/groovesalad-128-mp3.mp3".into())
    );
    assert_eq!(
        classify_query("https://stream.example.com/live"),
        RadioQuery::StreamUrl("https://stream.example.com/live".into())
    );
    assert_eq!(
        classify_query("http://myradio.example.org:8000/channel"),
        RadioQuery::StreamUrl("http://myradio.example.org:8000/channel".into())
    );
    assert_eq!(
        classify_query("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"),
        RadioQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("spotify:track:4uLU6hMCjMI75M1A2tKUQC"),
        RadioQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
        RadioQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("https://example.com/about"),
        RadioQuery::ForeignUrl
    );
    assert_eq!(classify_query("pop"), RadioQuery::SearchTerm);
    assert_eq!(classify_query(""), RadioQuery::SearchTerm);
}

#[test]
fn test_derive_stream_title() {
    assert_eq!(
        derive_stream_title("https://ice1.somafm.com/groovesalad-128.mp3"),
        "groovesalad-128 (ice1.somafm.com)"
    );
    assert_eq!(
        derive_stream_title("https://stream.example.com/"),
        "stream.example.com"
    );
}
