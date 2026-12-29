use base64::{Engine, engine::general_purpose::STANDARD};
use pssh_lib::wrap_pssh_box_from_uri;

const SAMPLE_WIDEVINE_PSSH_B64: &str =
    "AAAAW3Bzc2gAAAAA7e+LqXnWSs6jyCfc1R0h7QAAADsIARIQ62dqu8s0Xpa7z2FmMPGj2hoNd2lkZXZpbmVfdGVzdCIQZmtqM2xqYVNkZmFsa3IzaioCSEQyAA==";

#[test]
fn test_wrap_pssh_box_from_uri_accepts_full_box() {
    let uri = format!("data:text/plain;base64,{SAMPLE_WIDEVINE_PSSH_B64}");

    let box_bytes = wrap_pssh_box_from_uri(&uri).unwrap();

    assert_eq!(&box_bytes[4..8], b"pssh");
    assert_eq!(
        u32::from_be_bytes([box_bytes[0], box_bytes[1], box_bytes[2], box_bytes[3]]) as usize,
        box_bytes.len()
    );
}

#[test]
fn test_wrap_pssh_box_from_uri_wraps_16_byte_kid() {
    let kid = [1u8; 16];
    let uri = format!("data:text/plain;base64,{}", STANDARD.encode(kid));

    let box_bytes = wrap_pssh_box_from_uri(&uri).unwrap();

    assert_eq!(box_bytes.len(), 52);
    assert_eq!(&box_bytes[4..8], b"pssh");
    assert_eq!(&box_bytes[36..52], &kid);
}

#[test]
fn test_wrap_pssh_box_from_uri_rejects_invalid_length() {
    let uri = format!("data:text/plain;base64,{}", STANDARD.encode(b"short"));

    let result = wrap_pssh_box_from_uri(&uri);

    assert!(result.is_err());
}
