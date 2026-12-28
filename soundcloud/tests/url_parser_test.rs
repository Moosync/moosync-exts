use url_parser::{SoundcloudQuery, classify_query, is_short_link};

#[test]
fn classifies_soundcloud_urls() {
    assert_eq!(
        classify_query("https://soundcloud.com/daft-punk/aerodynamic"),
        SoundcloudQuery::Url("https://soundcloud.com/daft-punk/aerodynamic".to_string())
    );
    assert_eq!(
        classify_query("https://www.soundcloud.com/daft-punk/sets/discovery"),
        SoundcloudQuery::Url("https://www.soundcloud.com/daft-punk/sets/discovery".to_string())
    );
    assert_eq!(
        classify_query("https://m.soundcloud.com/daft-punk/aerodynamic?in=mix"),
        SoundcloudQuery::Url("https://soundcloud.com/daft-punk/aerodynamic?in=mix".to_string())
    );
    assert_eq!(
        classify_query("<https://on.soundcloud.com/abc123>"),
        SoundcloudQuery::Url("https://on.soundcloud.com/abc123".to_string())
    );
    assert_eq!(
        classify_query("https://soundcloud.com/daft-punk"),
        SoundcloudQuery::Url("https://soundcloud.com/daft-punk".to_string())
    );
}

#[test]
fn detects_short_links() {
    assert!(is_short_link("https://on.soundcloud.com/abc123"));
    assert!(!is_short_link("https://soundcloud.com/daft-punk/aerodynamic"));
    assert!(!is_short_link("https://open.spotify.com/track/123"));
}

#[test]
fn classifies_foreign_urls_and_search_terms() {
    assert_eq!(
        classify_query("spotify:track:4uLU6hMCjMI75M1A2tKUQC"),
        SoundcloudQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
        SoundcloudQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("https://music.apple.com/us/album/thriller/269572838"),
        SoundcloudQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("daft punk discovery"),
        SoundcloudQuery::SearchTerm
    );
    assert_eq!(classify_query("   "), SoundcloudQuery::SearchTerm);
}
