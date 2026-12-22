pub const DEFAULT_WS_PORT: u16 = 9090;

pub fn parse_listening_port(line: &str) -> Option<u16> {
    let idx = line.find("websocket server listening on")?;
    let rest = line[idx..].trim();
    let port_str = rest.rsplit(':').next()?.trim();
    let digits: String = port_str.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u16>().ok()
}

pub fn is_bind_failure(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("address already in use")
        || lower.contains("addrinuse")
        || lower.contains("failed to bind")
        || lower.contains("os error 98")
        || lower.contains("os error 48")
}

pub fn is_another_session_running(line: &str) -> bool {
    line.to_ascii_lowercase()
        .contains("another session is running")
}

pub fn is_error_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("error") || lower.contains("panic") || lower.contains("fatal")
}

pub fn next_candidate_port(current: u16) -> u16 {
    if current >= 65000 {
        DEFAULT_WS_PORT + 1
    } else {
        current.saturating_add(1)
    }
}
