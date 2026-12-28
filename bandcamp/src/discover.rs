//! Bandcamp Discover API client for analytics-seeded recommendations.

use futures::executor::block_on;
use moosync_edk::MoosyncResult;
use reqwest::Client;
use serde::{Deserialize, Serialize};

const DISCOVER_WEB_URL: &str = "https://bandcamp.com/api/discover/1/discover_web";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";

#[derive(Debug, Serialize)]
struct DiscoverWebRequest<'a> {
    tag_norm_names: Vec<&'a str>,
    geoname_id: u64,
    slice: &'a str,
    size: u32,
    include_result_types: Vec<&'a str>,
}

#[derive(Debug, Deserialize)]
struct DiscoverWebResponse {
    #[serde(default)]
    results: Vec<DiscoverResultItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DiscoverResultItem {
    pub band_id: Option<u64>,
    pub item_id: Option<u64>,
    pub item_type: Option<String>,
}

pub fn fetch_discover_items(
    client: &Client,
    tags: &[String],
    limit: u32,
) -> MoosyncResult<Vec<DiscoverResultItem>> {
    let tag_refs: Vec<&str> = tags.iter().map(String::as_str).collect();
    let req = DiscoverWebRequest {
        tag_norm_names: tag_refs,
        geoname_id: 0,
        slice: "best",
        size: limit.max(1).min(20),
        include_result_types: vec!["a", "t"],
    };
    let resp = block_on(
        client
            .post(DISCOVER_WEB_URL)
            .header("User-Agent", USER_AGENT)
            .json(&req)
            .send(),
    )
    .map_err(|e| format!("Bandcamp discover_web failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Bandcamp discover_web HTTP {}", resp.status()).into());
    }
    let parsed = block_on(resp.json::<DiscoverWebResponse>())
        .map_err(|e| format!("Invalid Bandcamp discover_web JSON: {e}"))?;
    Ok(parsed.results)
}
