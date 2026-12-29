use url::Url;

pub const EXTENSION_PACKAGE_NAME: &str = "app.moosync.spotify";
const PACKAGE_PREFIX: &str = "app.moosync.spotify:";
const SPOTIFY_TRACK_PREFIX: &str = "spotify:track:";
const SPOTIFY_HOSTS: &[&str] = &["open.spotify.com", "play.spotify.com", "spotify.com"];

const NOISE_TAGS: &[&str] = &[
    "official music video",
    "official lyric video",
    "official video",
    "official audio",
    "lyric video",
    "music video",
    "visualizer",
    "audio",
    "hd",
    "4k",
    "hq",
];

const UNWANTED_EDITION_KEYWORDS: &[&str] = &[
    "live",
    "karaoke",
    "instrumental",
    "cover",
    "tribute",
    "remix",
    "sped up",
    "slowed",
    "acapella",
    "a cappella",
    "8d",
    "nightcore",
    "lullaby",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackMatchCandidate {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
}

fn is_valid_track_id(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn extract_id_from_spotify_url(raw_url: &str) -> Option<String> {
    let trimmed = raw_url.trim();
    if let Some(id) = trimmed
        .strip_prefix(SPOTIFY_TRACK_PREFIX)
        .map(str::trim)
        .filter(|id| is_valid_track_id(id))
    {
        return Some(id.to_string());
    }
    let parsed = Url::parse(trimmed).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if !SPOTIFY_HOSTS.contains(&host.as_str()) {
        return None;
    }
    let mut segments: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|seg| !seg.is_empty()).collect())
        .unwrap_or_default();
    if segments.first().is_some_and(|s| s.starts_with("intl-")) {
        segments.remove(0);
    }
    if segments
        .first()
        .is_some_and(|s| s.eq_ignore_ascii_case("embed"))
    {
        segments.remove(0);
    }
    if let [kind, id, ..] = segments.as_slice()
        && kind.eq_ignore_ascii_case("track")
        && is_valid_track_id(id)
    {
        return Some((*id).to_string());
    }
    None
}

pub fn extract_own_track_id(
    id: Option<&str>,
    extension: Option<&str>,
    url: Option<&str>,
) -> Option<String> {
    if let Some(raw_id) = id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(after_pkg) = raw_id.strip_prefix(PACKAGE_PREFIX) {
            let stripped = after_pkg
                .trim()
                .strip_prefix(SPOTIFY_TRACK_PREFIX)
                .unwrap_or(after_pkg.trim())
                .trim();
            return is_valid_track_id(stripped).then(|| stripped.to_string());
        }
        if let Some(after_uri) = raw_id.strip_prefix(SPOTIFY_TRACK_PREFIX) {
            let stripped = after_uri.trim();
            return is_valid_track_id(stripped).then(|| stripped.to_string());
        }
        if extension == Some(EXTENSION_PACKAGE_NAME) {
            return is_valid_track_id(raw_id).then(|| raw_id.to_string());
        }
    }

    let is_own_or_unset_ext = matches!(extension, None | Some("") | Some(EXTENSION_PACKAGE_NAME));
    if is_own_or_unset_ext
        && let Some(raw_url) = url
    {
        return extract_id_from_spotify_url(raw_url);
    }

    None
}

fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_bracket_noise_tags(input: &str, open: char, close: char) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find(open) {
        output.push_str(&rest[..start]);
        let after_open = &rest[start + open.len_utf8()..];
        let Some(end_rel) = after_open.find(close) else {
            output.push_str(&rest[start..]);
            return output;
        };
        let inner = after_open[..end_rel].trim().to_lowercase();
        let is_noise = NOISE_TAGS.contains(&inner.as_str());
        if !is_noise {
            output.push(open);
            output.push_str(&after_open[..end_rel]);
            output.push(close);
        }
        rest = &after_open[end_rel + close.len_utf8()..];
    }

    output.push_str(rest);
    output
}

pub fn clean_title_for_search(raw: &str) -> String {
    let no_parens = strip_bracket_noise_tags(raw, '(', ')');
    let no_brackets = strip_bracket_noise_tags(&no_parens, '[', ']');
    collapse_whitespace(&no_brackets)
}

fn normalize_text(raw: &str) -> String {
    let mut buf = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                buf.push(lower);
            }
        } else {
            buf.push(' ');
        }
    }
    collapse_whitespace(&buf)
}

fn contains_word_sequence(haystack: &str, needle: &str) -> bool {
    if haystack.is_empty() || needle.is_empty() {
        return false;
    }
    let padded_haystack = format!(" {haystack} ");
    let padded_needle = format!(" {needle} ");
    padded_haystack.contains(&padded_needle)
}

fn strip_trailing_group(input: &str, open: char, close: char) -> Option<&str> {
    let trimmed = input.trim_end();
    if !trimmed.ends_with(close) {
        return None;
    }
    let open_idx = trimmed.rfind(open)?;
    let prefix = trimmed[..open_idx].trim_end();
    (!prefix.is_empty()).then_some(prefix)
}

fn extract_base_title(raw: &str) -> String {
    let mut current = raw.trim();
    loop {
        if let Some(prefix) = strip_trailing_group(current, '(', ')') {
            current = prefix;
        } else if let Some(prefix) = strip_trailing_group(current, '[', ']') {
            current = prefix;
        } else if let Some((prefix, _)) = current.rsplit_once(" - ") {
            let trimmed = prefix.trim_end();
            if trimmed.is_empty() {
                break;
            }
            current = trimmed;
        } else {
            break;
        }
    }
    normalize_text(current)
}

fn clean_artist_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();
    let without_topic = if let Some(idx) = lower.rfind(" - topic") {
        if idx + " - topic".len() == lower.len() {
            trimmed[..idx].trim()
        } else {
            trimmed
        }
    } else {
        trimmed
    };
    if without_topic.is_empty() || without_topic.eq_ignore_ascii_case("unknown artist") {
        return None;
    }
    Some(without_topic.to_string())
}

fn split_artist_parts(raw: &str) -> Vec<String> {
    let lowered = raw.to_lowercase();
    let mut normalized = lowered
        .replace(" featuring ", "|")
        .replace(" feat. ", "|")
        .replace(" feat ", "|")
        .replace(" ft. ", "|")
        .replace(" ft ", "|")
        .replace(" and ", "|")
        .replace(" x ", "|");
    for sep in [',', '&', ';', '/'] {
        normalized = normalized.replace(sep, "|");
    }
    normalized
        .split('|')
        .map(normalize_text)
        .filter(|part| !part.is_empty())
        .collect()
}

pub fn build_fallback_search_query(title: Option<&str>, artists: &[&str]) -> Option<String> {
    let clean_title = clean_title_for_search(title?);
    if clean_title.is_empty() {
        return None;
    }
    let primary_artist = artists.iter().find_map(|artist| clean_artist_name(artist));
    if let Some(artist) = primary_artist {
        let norm_title = normalize_text(&clean_title);
        let norm_artist = normalize_text(&artist);
        if !norm_artist.is_empty() && !contains_word_sequence(&norm_title, &norm_artist) {
            return Some(format!("{clean_title} {artist}"));
        }
    }
    Some(clean_title)
}

fn score_candidate(
    norm_query_title: &str,
    base_query_title: &str,
    raw_norm_query_title: &str,
    cleaned_query_artists: &[String],
    norm_query_artists_full: &[String],
    query_artist_parts: &[String],
    norm_query_album: Option<&str>,
    base_query_album: Option<&str>,
    query_duration_secs: Option<i64>,
    candidate: &TrackMatchCandidate,
) -> Option<i32> {
    let norm_cand_title = normalize_text(&candidate.title);
    let base_cand_title = extract_base_title(&candidate.title);
    let mut score = if norm_cand_title == norm_query_title {
        100
    } else if !base_query_title.is_empty() && base_cand_title == base_query_title {
        70
    } else if contains_word_sequence(&norm_cand_title, base_query_title)
        || contains_word_sequence(base_query_title, &norm_cand_title)
    {
        35
    } else {
        return None;
    };

    for keyword in UNWANTED_EDITION_KEYWORDS {
        if contains_word_sequence(&norm_cand_title, keyword)
            && !contains_word_sequence(norm_query_title, keyword)
        {
            score -= 45;
        }
    }

    if !cleaned_query_artists.is_empty() {
        let norm_cand_artist = normalize_text(&candidate.artist);
        let cand_artist_parts = split_artist_parts(&candidate.artist);
        let exact_full_artist = norm_query_artists_full
            .iter()
            .any(|qa| qa == &norm_cand_artist);
        let shared_artist_part = query_artist_parts
            .iter()
            .any(|qa| cand_artist_parts.iter().any(|ca| ca == qa));
        let artist_in_raw_title = contains_word_sequence(raw_norm_query_title, &norm_cand_artist);

        if exact_full_artist {
            score += 80;
        } else if shared_artist_part {
            score += 50;
        } else if artist_in_raw_title {
            score += 30;
        } else {
            return None;
        }
    }

    if let (Some(qa), Some(ca_raw)) = (norm_query_album, candidate.album.as_deref()) {
        let norm_cand_album = normalize_text(ca_raw);
        let base_cand_album = extract_base_title(ca_raw);
        if (!qa.is_empty() && norm_cand_album == qa)
            || base_query_album.is_some_and(|bq| !bq.is_empty() && base_cand_album == bq)
        {
            score += 20;
        }
    }

    if let (Some(q_secs), Some(c_ms)) = (query_duration_secs, candidate.duration_ms)
        && q_secs > 0
        && c_ms > 0
    {
        let c_secs = (c_ms / 1000) as i64;
        let diff = (q_secs - c_secs).abs();
        if diff > 90 {
            return None;
        } else if diff <= 3 {
            score += 30;
        } else if diff <= 10 {
            score += 15;
        } else if diff <= 20 {
            score += 5;
        } else if diff > 30 {
            score -= 30;
        }
    }

    Some(score)
}

pub fn select_best_fallback_match(
    query_title: &str,
    query_artists: &[&str],
    query_album: Option<&str>,
    query_duration_secs: Option<i64>,
    candidates: &[TrackMatchCandidate],
) -> Option<String> {
    let cleaned_title = clean_title_for_search(query_title);
    let norm_query_title = normalize_text(&cleaned_title);
    if norm_query_title.is_empty() {
        return None;
    }
    let base_query_title = extract_base_title(&cleaned_title);
    let raw_norm_query_title = normalize_text(query_title);

    let cleaned_query_artists: Vec<String> = query_artists
        .iter()
        .filter_map(|artist| clean_artist_name(artist))
        .collect();
    let norm_query_artists_full: Vec<String> = cleaned_query_artists
        .iter()
        .map(|artist| normalize_text(artist))
        .filter(|artist| !artist.is_empty())
        .collect();
    let query_artist_parts: Vec<String> = cleaned_query_artists
        .iter()
        .flat_map(|artist| split_artist_parts(artist))
        .collect();

    let norm_query_album = query_album
        .map(normalize_text)
        .filter(|album| !album.is_empty());
    let base_query_album = query_album
        .map(extract_base_title)
        .filter(|album| !album.is_empty());

    let min_score = if cleaned_query_artists.is_empty() {
        70
    } else {
        50
    };

    let mut best: Option<(i32, &str)> = None;
    for candidate in candidates {
        if let Some(score) = score_candidate(
            &norm_query_title,
            &base_query_title,
            &raw_norm_query_title,
            &cleaned_query_artists,
            &norm_query_artists_full,
            &query_artist_parts,
            norm_query_album.as_deref(),
            base_query_album.as_deref(),
            query_duration_secs,
            candidate,
        )
            && score >= min_score
            && best.is_none_or(|(best_score, _)| score > best_score)
        {
            best = Some((score, candidate.id.as_str()));
        }
    }

    best.map(|(_, id)| id.to_string())
}
