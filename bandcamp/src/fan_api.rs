//! Authenticated Bandcamp fan collection, wishlist, following, and purchased stream APIs.

use bandcamp::Album as BcAlbum;
use futures::executor::block_on;
use moosync_edk::MoosyncResult;
use reqwest::{Client, header::COOKIE};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const COLLECTION_SUMMARY_URL: &str = "https://bandcamp.com/api/fan/2/collection_summary";
const COLLECTION_ITEMS_URL: &str = "https://bandcamp.com/api/fancollection/1/collection_items";
const WISHLIST_ITEMS_URL: &str = "https://bandcamp.com/api/fancollection/1/wishlist_items";
const FOLLOWING_BANDS_URL: &str = "https://bandcamp.com/api/fancollection/1/following_bands";
const COLLECT_ITEM_URL: &str = "https://bandcamp.com/api/fancollection/1/collect_item";
const UNCOLLECT_ITEM_URL: &str = "https://bandcamp.com/api/fancollection/1/uncollect_item";
const TRALBUM_DETAILS_URL: &str = "https://bandcamp.com/api/mobile/25/tralbum_details";

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";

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
    pub item_title: Option<String>,
    pub band_name: Option<String>,
    pub item_url: Option<String>,
    pub item_art_id: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FollowedBand {
    pub band_id: u64,
    pub name: Option<String>,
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

pub fn verify_identity(client: &Client, identity: &str) -> MoosyncResult<FanIdentity> {
    let resp = block_on(
        client
            .get(COLLECTION_SUMMARY_URL)
            .header("User-Agent", USER_AGENT)
            .header(COOKIE, cookie_header(identity))
            .send(),
    )
    .map_err(|e| format!("Bandcamp identity verification failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Bandcamp identity rejected: HTTP {}", resp.status()).into());
    }
    let body = block_on(resp.json::<CollectionSummaryResponse>())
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
    client: &Client,
    identity: &str,
    fan_id: u64,
    older_than_token: Option<&str>,
    count: u32,
) -> MoosyncResult<(Vec<FanItem>, Option<String>)> {
    fetch_fan_items_page(client, identity, COLLECTION_ITEMS_URL, fan_id, older_than_token, count)
}

pub fn fetch_wishlist_items(
    client: &Client,
    identity: &str,
    fan_id: u64,
    older_than_token: Option<&str>,
    count: u32,
) -> MoosyncResult<(Vec<FanItem>, Option<String>)> {
    fetch_fan_items_page(client, identity, WISHLIST_ITEMS_URL, fan_id, older_than_token, count)
}

fn fetch_fan_items_page(
    client: &Client,
    identity: &str,
    endpoint: &str,
    fan_id: u64,
    older_than_token: Option<&str>,
    count: u32,
) -> MoosyncResult<(Vec<FanItem>, Option<String>)> {
    let token = older_than_token.unwrap_or("9999999999:9999999999:a::");
    let resp = block_on(
        client
            .post(endpoint)
            .header("User-Agent", USER_AGENT)
            .header(COOKIE, cookie_header(identity))
            .json(&FanCollectionRequest {
                fan_id,
                older_than_token: token,
                count,
            })
            .send(),
    )
    .map_err(|e| format!("Bandcamp fancollection request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Bandcamp fancollection HTTP {}", resp.status()).into());
    }
    let parsed = block_on(resp.json::<FanCollectionPageResponse>())
        .map_err(|e| format!("Invalid Bandcamp fancollection JSON: {e}"))?;
    let next_token = if parsed.more_available {
        parsed.last_token
    } else {
        None
    };
    Ok((parsed.items, next_token))
}

pub fn fetch_following_bands(
    client: &Client,
    identity: &str,
    fan_id: u64,
    older_than_token: Option<&str>,
    count: u32,
) -> MoosyncResult<(Vec<FollowedBand>, Option<String>)> {
    let token = older_than_token.unwrap_or("9999999999:9999999999");
    let resp = block_on(
        client
            .post(FOLLOWING_BANDS_URL)
            .header("User-Agent", USER_AGENT)
            .header(COOKIE, cookie_header(identity))
            .json(&FanCollectionRequest {
                fan_id,
                older_than_token: token,
                count,
            })
            .send(),
    )
    .map_err(|e| format!("Bandcamp following_bands request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Bandcamp following_bands HTTP {}", resp.status()).into());
    }
    let parsed = block_on(resp.json::<FollowingBandsPageResponse>())
        .map_err(|e| format!("Invalid Bandcamp following_bands JSON: {e}"))?;
    let next_token = if parsed.more_available {
        parsed.last_token
    } else {
        None
    };
    Ok((parsed.followeers, next_token))
}

pub fn fetch_authenticated_tralbum(
    client: &Client,
    identity: &str,
    band_id: u64,
    tralbum_type: char,
    tralbum_id: u64,
) -> MoosyncResult<BcAlbum> {
    let url = format!(
        "{TRALBUM_DETAILS_URL}?band_id={band_id}&tralbum_id={tralbum_id}&tralbum_type={tralbum_type}"
    );
    let resp = block_on(
        client
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .header(COOKIE, cookie_header(identity))
            .send(),
    )
    .map_err(|e| format!("Bandcamp tralbum_details request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Bandcamp tralbum_details HTTP {}", resp.status()).into());
    }
    block_on(resp.json::<BcAlbum>())
        .map_err(|e| format!("Invalid Bandcamp tralbum_details JSON: {e}").into())
}

pub fn fetch_tralbum_raw_json(
    client: &Client,
    identity: Option<&str>,
    band_id: u64,
    tralbum_type: char,
    tralbum_id: u64,
) -> MoosyncResult<String> {
    let url = format!(
        "{TRALBUM_DETAILS_URL}?band_id={band_id}&tralbum_id={tralbum_id}&tralbum_type={tralbum_type}"
    );
    let mut req = client.get(&url).header("User-Agent", USER_AGENT);
    if let Some(cookie) = identity {
        req = req.header(COOKIE, cookie_header(cookie));
    }
    let resp = block_on(req.send()).map_err(|e| format!("Bandcamp raw tralbum failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Bandcamp raw tralbum HTTP {}", resp.status()).into());
    }
    block_on(resp.text()).map_err(|e| format!("Bandcamp raw tralbum text error: {e}").into())
}

pub fn set_wishlist_item(
    client: &Client,
    identity: &str,
    fan_url: &str,
    fan_id: u64,
    item_id: u64,
    item_type: &str,
    add: bool,
) -> MoosyncResult<()> {
    let page_resp = block_on(
        client
            .get(fan_url)
            .header("User-Agent", USER_AGENT)
            .header(COOKIE, cookie_header(identity))
            .send(),
    )
    .map_err(|e| format!("Failed to fetch Bandcamp fan page for crumb: {e}"))?;
    let html = block_on(page_resp.text()).unwrap_or_default();
    let crumb = extract_wishlist_crumb(&html)
        .ok_or("Could not extract Bandcamp CSRF crumb for wishlist action")?;
    let endpoint = if add {
        COLLECT_ITEM_URL
    } else {
        UNCOLLECT_ITEM_URL
    };
    let form = [
        ("fan_id", fan_id.to_string()),
        ("item_id", item_id.to_string()),
        ("item_type", item_type.to_string()),
        ("crumb", crumb),
    ];
    let resp = block_on(
        client
            .post(endpoint)
            .header("User-Agent", USER_AGENT)
            .header(COOKIE, cookie_header(identity))
            .form(&form)
            .send(),
    )
    .map_err(|e| format!("Bandcamp wishlist mutation failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Bandcamp wishlist mutation HTTP {}", resp.status()).into());
    }
    Ok(())
}

fn extract_wishlist_crumb(html: &str) -> Option<String> {
    let marker = "data-blob=\"";
    let start = html.find(marker)? + marker.len();
    let rest = &html[start..];
    let end = rest.find('"')?;
    let unescaped = rest[..end].replace("&quot;", "\"").replace("&amp;", "&");
    let parsed: Value = serde_json::from_str(&unescaped).ok()?;
    parsed
        .get("identities")
        .and_then(|v| v.get("fan"))
        .and_then(|v| v.get("crumbs"))
        .and_then(|v| v.get("fancollection/1/collect_item"))
        .or_else(|| parsed.get("crumbs").and_then(|v| v.get("fancollection/1/collect_item")))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}
