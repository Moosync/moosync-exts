use url_parser::{JellyfinQuery, classify_query};

#[test]
fn test_classify_jellyfin_and_emby_urls() {
    let server = "http://127.0.0.1:8096";
    assert_eq!(
        classify_query(
            "http://127.0.0.1:8096/web/index.html#!/details?id=d5ef2ab308435e2ff69afec808050318&serverId=abc",
            server
        ),
        JellyfinQuery::ItemId("d5ef2ab308435e2ff69afec808050318".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:8096/web/#/details?id=album123", server),
        JellyfinQuery::ItemId("album123".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:8096/#!/item?id=emby456", server),
        JellyfinQuery::ItemId("emby456".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:8096/web/index.html#!/music?id=artist789", server),
        JellyfinQuery::ItemId("artist789".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:8096/Items/pl999", server),
        JellyfinQuery::ItemId("pl999".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:8096/Users/u1/Items/song111", server),
        JellyfinQuery::ItemId("song111".into())
    );
    assert_eq!(
        classify_query("http://127.0.0.1:8096/Audio/song222/universal?ApiKey=x", server),
        JellyfinQuery::ItemId("song222".into())
    );
}

#[test]
fn test_classify_foreign_and_unsupported_urls() {
    let server = "http://127.0.0.1:8096";
    assert_eq!(
        classify_query("http://127.0.0.1:8096/web/index.html#!/home", server),
        JellyfinQuery::UnsupportedServerUrl
    );
    assert_eq!(
        classify_query("http://127.0.0.1:9000/Items/song111", server),
        JellyfinQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC", server),
        JellyfinQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("spotify:track:4uLU6hMCjMI75M1A2tKUQC", server),
        JellyfinQuery::ForeignUrl
    );
    assert_eq!(
        classify_query("https://www.youtube.com/watch?v=dQw4w9WgXcQ", server),
        JellyfinQuery::ForeignUrl
    );
    assert_eq!(classify_query("Midnight", server), JellyfinQuery::SearchTerm);
    assert_eq!(classify_query("", server), JellyfinQuery::SearchTerm);
}
