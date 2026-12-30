//! Authenticated Bandcamp fan collection, wishlist, following, and purchased stream APIs.

use std::sync::LazyLock;

use bandcamp::Album as BcAlbum;
use moosync_edk::{
    MoosyncResult,
    http::{HttpRequest, batch_request, request},
    warn,
};
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use url::form_urlencoded;

const COLLECTION_SUMMARY_URL: &str = "https://bandcamp.com/api/fan/2/collection_summary";
const COLLECTION_ITEMS_URL: &str = "https://bandcamp.com/api/fancollection/1/collection_items";
const WISHLIST_ITEMS_URL: &str = "https://bandcamp.com/api/fancollection/1/wishlist_items";
const FOLLOWING_BANDS_URL: &str = "https://bandcamp.com/api/fancollection/1/following_bands";
const COLLECT_ITEM_URL: &str = "https://bandcamp.com/api/fancollection/1/collect_item";
const UNCOLLECT_ITEM_URL: &str = "https://bandcamp.com/api/fancollection/1/uncollect_item";
const TRALBUM_DETAILS_URL: &str = "https://bandcamp.com/api/mobile/25/tralbum_details";

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";

static DATA_BLOB_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("[data-blob]").expect("valid data-blob selector"));

#[derive(Debug, Clone)]
pub struct FanIdentity {
    pub fan_id: u64,
    pub username: String,
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FanItem {
    pub band_id: u64,
    pub item_id: u64,
    pub item_type: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FollowedBand {
    pub band_id: u64,
}

#[derive(Debug, Deserialize)]
struct CollectionSummaryResponse {
    fan_id: u64,
    collection_summary: Option<CollectionSummaryInner>,
}

#[derive(Debug, Deserialize)]
struct CollectionSummaryInner {
    username: Option<String>,
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FanCollectionPageResponse {
    #[serde(default)]
    items: Vec<FanItem>,
    #[serde(default)]
    more_available: bool,
    last_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FollowingBandsPageResponse {
    #[serde(default)]
    followeers: Vec<FollowedBand>,
    #[serde(default)]
    more_available: bool,
    last_token: Option<String>,
}

#[derive(Debug, Serialize)]
struct FanCollectionRequest<'a> {
    fan_id: u64,
    older_than_token: &'a str,
    count: u32,
}

fn cookie_header(identity: &str) -> String {
    format!("identity={identity}")
}

fn post_fancollection_page<T: DeserializeOwned>(
    identity: &str,
    endpoint: &str,
    label: &str,
    fan_id: u64,
    older_than_token: &str,
    count: u32,
) -> MoosyncResult<T> {
    let payload = FanCollectionRequest {
        fan_id,
        older_than_token,
        count,
    };
    let req = HttpRequest::post(endpoint)
        .header("User-Agent", USER_AGENT)
        .header("Cookie", cookie_header(identity))
        .json(&payload)
        .map_err(|e| format!("Bandcamp {label} serialize failed: {e}"))?;
    let resp = request(&req).map_err(|e| format!("Bandcamp {label} request failed: {e}"))?;
    if !resp.is_success() {
        return Err(format!("Bandcamp {label} HTTP {}", resp.status_code).into());
    }
    resp.json()
        .map_err(|e| format!("Invalid Bandcamp {label} JSON: {e}").into())
}

pub fn verify_identity(identity: &str) -> MoosyncResult<FanIdentity> {
    let req = HttpRequest::get(COLLECTION_SUMMARY_URL)
        .header("User-Agent", USER_AGENT)
        .header("Cookie", cookie_header(identity));
    let resp = request(&req).map_err(|e| format!("Bandcamp identity verification failed: {e}"))?;
    if !resp.is_success() {
        return Err(format!("Bandcamp identity rejected: HTTP {}", resp.status_code).into());
    }
    let body: CollectionSummaryResponse = resp
        .json()
        .map_err(|e| format!("Invalid Bandcamp collection_summary JSON: {e}"))?;
    let username = body
        .collection_summary
        .as_ref()
        .and_then(|s| s.username.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("Fan {}", body.fan_id));
    let url = body
        .collection_summary
        .as_ref()
        .and_then(|s| s.url.clone())
        .unwrap_or_else(|| format!("https://bandcamp.com/{username}"));
    Ok(FanIdentity {
        fan_id: body.fan_id,
        username,
        url,
    })
}

pub fn fetch_collection_items(
    identity: &str,
    fan_id: u64,
    older_than_token: Option<&str>,
    count: u32,
) -> MoosyncResult<(Vec<FanItem>, Option<String>)> {
    let token = older_than_token.unwrap_or("9999999999:9999999999:a::");
    let parsed: FanCollectionPageResponse = post_fancollection_page(
        identity,
        COLLECTION_ITEMS_URL,
        "fancollection",
        fan_id,
        token,
        count,
    )?;
    let next_token = parsed.more_available.then_some(parsed.last_token).flatten();
    Ok((parsed.items, next_token))
}

pub fn fetch_wishlist_items(
    identity: &str,
    fan_id: u64,
    older_than_token: Option<&str>,
    count: u32,
) -> MoosyncResult<(Vec<FanItem>, Option<String>)> {
    let token = older_than_token.unwrap_or("9999999999:9999999999:a::");
    let parsed: FanCollectionPageResponse = post_fancollection_page(
        identity,
        WISHLIST_ITEMS_URL,
        "fancollection",
        fan_id,
        token,
        count,
    )?;
    let next_token = parsed.more_available.then_some(parsed.last_token).flatten();
    Ok((parsed.items, next_token))
}

pub fn fetch_following_bands(
    identity: &str,
    fan_id: u64,
    older_than_token: Option<&str>,
    count: u32,
) -> MoosyncResult<(Vec<FollowedBand>, Option<String>)> {
    let token = older_than_token.unwrap_or("9999999999:9999999999");
    let parsed: FollowingBandsPageResponse = post_fancollection_page(
        identity,
        FOLLOWING_BANDS_URL,
        "following_bands",
        fan_id,
        token,
        count,
    )?;
    let next_token = parsed.more_available.then_some(parsed.last_token).flatten();
    Ok((parsed.followeers, next_token))
}

/// Builds a Bandcamp mobile `tralbum_details` HTTP request with optional `identity` cookie.
pub fn build_tralbum_details_request(
    identity: Option<&str>,
    band_id: u64,
    tralbum_type: char,
    tralbum_id: u64,
) -> HttpRequest {
    let url = format!(
        "{TRALBUM_DETAILS_URL}?band_id={band_id}&tralbum_id={tralbum_id}&tralbum_type={tralbum_type}"
    );
    let mut req = HttpRequest::get(url).header("User-Agent", USER_AGENT);
    if let Some(cookie) = identity {
        req = req.header("Cookie", cookie_header(cookie));
    }
    req
}

/// Fetches raw JSON for a single Bandcamp tralbum via the mobile API.
pub fn fetch_tralbum_raw_json(
    identity: Option<&str>,
    band_id: u64,
    tralbum_type: char,
    tralbum_id: u64,
) -> MoosyncResult<String> {
    let req = build_tralbum_details_request(identity, band_id, tralbum_type, tralbum_id);
    let resp = request(&req).map_err(|e| format!("Bandcamp tralbum_details request failed: {e}"))?;
    if !resp.is_success() {
        return Err(format!("Bandcamp tralbum_details HTTP {}", resp.status_code).into());
    }
    resp.text()
        .map_err(|e| format!("Bandcamp tralbum_details UTF-8 error: {e}").into())
}

/// Fetches multiple Bandcamp tralbums concurrently via host `batch_request`.
pub fn fetch_tralbums_batch(
    identity: Option<&str>,
    targets: &[(u64, char, u64)],
) -> Vec<Option<BcAlbum>> {
    if targets.is_empty() {
        return Vec::new();
    }
    let requests: Vec<HttpRequest> = targets
        .iter()
        .map(|&(band_id, tralbum_type, tralbum_id)| {
            build_tralbum_details_request(identity, band_id, tralbum_type, tralbum_id)
        })
        .collect();
    let responses = match batch_request(&requests) {
        Ok(resps) => resps,
        Err(err) => {
            warn!("Bandcamp batch tralbum_details request failed: {err}");
            return Vec::new();
        }
    };
    responses
        .into_iter()
        .map(|resp| {
            if !resp.is_success() {
                warn!("Bandcamp batch tralbum_details returned HTTP {}", resp.status_code);
                return None;
            }
            match serde_json::from_slice::<BcAlbum>(&resp.body) {
                Ok(album) => Some(album),
                Err(err) => {
                    warn!("Failed to parse Bandcamp batch tralbum_details response: {err}");
                    None
                }
            }
        })
        .collect()
}

pub fn fetch_authenticated_tralbum(
    identity: &str,
    band_id: u64,
    tralbum_type: char,
    tralbum_id: u64,
) -> MoosyncResult<BcAlbum> {
    let raw = fetch_tralbum_raw_json(Some(identity), band_id, tralbum_type, tralbum_id)?;
    serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid Bandcamp tralbum_details JSON: {e}").into())
}

pub fn set_wishlist_item(
    identity: &str,
    fan_url: &str,
    fan_id: u64,
    item_id: u64,
    item_type: &str,
    add: bool,
) -> MoosyncResult<()> {
    let page_req = HttpRequest::get(fan_url)
        .header("User-Agent", USER_AGENT)
        .header("Cookie", cookie_header(identity));
    let page_resp =
        request(&page_req).map_err(|e| format!("Failed to fetch Bandcamp fan page for crumb: {e}"))?;
    let html = page_resp.text().unwrap_or_default();
    let crumb = extract_wishlist_crumb(&html)
        .ok_or("Could not extract Bandcamp CSRF crumb for wishlist action")?;
    let endpoint = if add {
        COLLECT_ITEM_URL
    } else {
        UNCOLLECT_ITEM_URL
    };
    let encoded_form = form_urlencoded::Serializer::new(String::new())
        .append_pair("fan_id", &fan_id.to_string())
        .append_pair("item_id", &item_id.to_string())
        .append_pair("item_type", item_type)
        .append_pair("crumb", &crumb)
        .finish();
    let req = HttpRequest::post(endpoint)
        .header("User-Agent", USER_AGENT)
        .header("Cookie", cookie_header(identity))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(encoded_form.into_bytes());
    let resp = request(&req).map_err(|e| format!("Bandcamp wishlist mutation failed: {e}"))?;
    if !resp.is_success() {
        return Err(format!("Bandcamp wishlist mutation HTTP {}", resp.status_code).into());
    }
    Ok(())
}

fn extract_wishlist_crumb(html: &str) -> Option<String> {
    let document = Html::parse_document(html);
    for element in document.select(&DATA_BLOB_SELECTOR) {
        let Some(blob) = element.value().attr("data-blob") else {
            continue;
        };
        let Ok(parsed) = serde_json::from_str::<Value>(blob) else {
            continue;
        };
        if let Some(crumb) = parsed
            .get("identities")
            .and_then(|v| v.get("fan"))
            .and_then(|v| v.get("crumbs"))
            .and_then(|v| v.get("fancollection/1/collect_item"))
            .or_else(|| {
                parsed
                    .get("crumbs")
                    .and_then(|v| v.get("fancollection/1/collect_item"))
            })
            .and_then(Value::as_str)
        {
            return Some(crumb.to_owned());
        }
    }
    None
}
