use lyrics_parser_lib::{extract_lyrics_from_html, extract_lyrics_from_tralbum_json};

#[test]
fn test_extract_lyrics_from_tralbum_json() {
    let payload = r#"{
        "tracks": [
            {"track_id": 11, "lyrics": "First line\nSecond line  \n"},
            {"track_id": 22, "lyrics": null}
        ]
    }"#;

    let hit = extract_lyrics_from_tralbum_json(payload, Some(11));
    let miss = extract_lyrics_from_tralbum_json(payload, Some(22));

    assert_eq!(hit.as_deref(), Some("First line\nSecond line"));
    assert_eq!(miss, None);
}

#[test]
fn test_extract_lyrics_from_html() {
    let html = r#"<html><body><div class="tralbumData lyricsText">Hello world<br/>Line two</div></body></html>"#;

    let extracted = extract_lyrics_from_html(html);

    assert_eq!(extracted.as_deref(), Some("Hello world\nLine two"));
}
