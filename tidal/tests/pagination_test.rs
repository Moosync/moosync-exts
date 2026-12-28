use pagination_lib::{next_page_token, parse_offset};

#[test]
fn test_offset_and_next_page_token() {
    assert_eq!(parse_offset(None), 0);
    assert_eq!(parse_offset(Some("30")), 30);
    assert_eq!(parse_offset(Some("bad")), 0);
    assert_eq!(next_page_token(0, 30, 100), Some("30".to_string()));
    assert_eq!(next_page_token(70, 30, 100), None);
    assert_eq!(next_page_token(0, 0, 100), None);
}
