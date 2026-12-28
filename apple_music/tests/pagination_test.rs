use pagination_lib::{
    ARTIST_SONGS_PAGE_LIMIT, TRACKS_PAGE_LIMIT, ensure_limit_param, extract_next_page_token,
    resolve_page_path, validate_page_token,
};

#[test]
fn validate_page_token_accepts_v1_relative_paths() {
    assert_eq!(
        validate_page_token("/v1/catalog/in/artists/32940/view/top-songs?offset=50"),
        Ok("/v1/catalog/in/artists/32940/view/top-songs?offset=50")
    );
    assert_eq!(
        validate_page_token("  /v1/me/library/playlists/p.123/tracks?offset=100  "),
        Ok("/v1/me/library/playlists/p.123/tracks?offset=100")
    );
}

#[test]
fn validate_page_token_rejects_invalid_and_unsafe_values() {
    assert!(validate_page_token("").is_err());
    assert!(validate_page_token("   ").is_err());
    assert!(validate_page_token("/v2/catalog/us/songs").is_err());
    assert!(validate_page_token("https://evil.example/v1/catalog/us/songs").is_err());
    assert!(validate_page_token("/v1/catalog/us/songs?redirect=https://evil.example").is_err());
    assert!(validate_page_token("/v1/catalog/../me/storefront").is_err());
}

#[test]
fn ensure_limit_param_appends_only_when_missing() {
    assert_eq!(
        ensure_limit_param(
            "/v1/catalog/in/artists/32940/view/top-songs?offset=50",
            ARTIST_SONGS_PAGE_LIMIT
        ),
        "/v1/catalog/in/artists/32940/view/top-songs?offset=50&limit=50"
    );
    assert_eq!(
        ensure_limit_param(
            "/v1/me/library/playlists/p.123/tracks?limit=100&offset=100",
            TRACKS_PAGE_LIMIT
        ),
        "/v1/me/library/playlists/p.123/tracks?limit=100&offset=100"
    );
    assert_eq!(
        ensure_limit_param("/v1/catalog/in/albums/269572838/tracks", TRACKS_PAGE_LIMIT),
        "/v1/catalog/in/albums/269572838/tracks?limit=100"
    );
}

#[test]
fn resolve_page_path_uses_initial_or_validates_token() {
    let initial = "/v1/catalog/in/artists/32940/view/top-songs?limit=50";
    assert_eq!(
        resolve_page_path(initial, None, ARTIST_SONGS_PAGE_LIMIT),
        Ok(initial.to_string())
    );
    assert_eq!(
        resolve_page_path(initial, Some("   "), ARTIST_SONGS_PAGE_LIMIT),
        Ok(initial.to_string())
    );
    assert_eq!(
        resolve_page_path(
            initial,
            Some("/v1/catalog/in/artists/32940/view/top-songs?offset=50"),
            ARTIST_SONGS_PAGE_LIMIT
        ),
        Ok("/v1/catalog/in/artists/32940/view/top-songs?offset=50&limit=50".to_string())
    );
    assert!(
        resolve_page_path(
            initial,
            Some("https://evil.example/v1/foo"),
            ARTIST_SONGS_PAGE_LIMIT
        )
        .is_err()
    );
}

#[test]
fn extract_next_page_token_handles_next_empty_cycle_and_invalid() {
    let current = "/v1/catalog/in/artists/32940/view/top-songs?limit=50";
    assert_eq!(
        extract_next_page_token(
            Some("/v1/catalog/in/artists/32940/view/top-songs?offset=50"),
            current,
            false,
            ARTIST_SONGS_PAGE_LIMIT
        ),
        Some("/v1/catalog/in/artists/32940/view/top-songs?offset=50&limit=50".to_string())
    );
    assert_eq!(
        extract_next_page_token(
            Some("/v1/catalog/in/artists/32940/view/top-songs?offset=50&limit=50"),
            current,
            false,
            ARTIST_SONGS_PAGE_LIMIT
        ),
        Some("/v1/catalog/in/artists/32940/view/top-songs?offset=50&limit=50".to_string())
    );
    assert_eq!(
        extract_next_page_token(
            Some("/v1/catalog/in/artists/32940/view/top-songs?offset=50"),
            current,
            true,
            ARTIST_SONGS_PAGE_LIMIT
        ),
        None
    );
    assert_eq!(
        extract_next_page_token(
            Some("/v1/catalog/in/artists/32940/view/top-songs?limit=50"),
            current,
            false,
            ARTIST_SONGS_PAGE_LIMIT
        ),
        None
    );
    assert_eq!(
        extract_next_page_token(
            Some("https://evil.example/v1/bad"),
            current,
            false,
            ARTIST_SONGS_PAGE_LIMIT
        ),
        None
    );
    assert_eq!(
        extract_next_page_token(None, current, false, ARTIST_SONGS_PAGE_LIMIT),
        None
    );
}
