//! Bandcamp Discover API client for analytics-seeded recommendations.

use moosync_edk::{
    MoosyncResult,
    http::{HttpRequest, request},
};
use serde::{Deserialize, Serialize};

use crate::fan_api::USER_AGENT;

const DISCOVER_WEB_URL: &str = "https://bandcamp.com/api/discover/1/discover_web";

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

pub fn fetch_discover_items(tags: &[String], limit: u32) -> MoosyncResult<Vec<DiscoverResultItem>> {
    let tag_refs: Vec<&str> = tags.iter().map(String::as_str).collect();
    let payload = DiscoverWebRequest {
        tag_norm_names: tag_refs,
        geoname_id: 0,
        slice: "best",
        size: limit.clamp(1, 20),
        include_result_types: vec!["a", "t"],
    };
    let req = HttpRequest::post(DISCOVER_WEB_URL)
        .header("User-Agent", USER_AGENT)
        .json(&payload)
        .map_err(|e| format!("Bandcamp discover_web serialize failed: {e}"))?;
    let resp = request(&req).map_err(|e| format!("Bandcamp discover_web failed: {e}"))?;
    if !resp.is_success() {
        return Err(format!("Bandcamp discover_web HTTP {}", resp.status_code).into());
    }
    let parsed: DiscoverWebResponse = resp
        .json()
        .map_err(|e| format!("Invalid Bandcamp discover_web JSON: {e}"))?;
    Ok(parsed.results)
}
