//! Emby URL path rewriting and comma-collapsed query parameter helpers.

use url::Url;

use crate::mapper::encode_component;

const EMBY_COMMA_KEYS: &[&str] = &[
    "fields",
    "includeItemTypes",
    "excludeItemTypes",
    "sortBy",
    "sortOrder",
    "filters",
    "mediaTypes",
    "artistIds",
    "albumArtistIds",
    "albumIds",
];

pub fn rewrite_emby_path(path: &str, user_id: &str) -> Option<String> {
    if user_id.is_empty() {
        return None;
    }
    let uid = encode_component(user_id);

    if let Some(prefix) = path.strip_suffix("/Items") {
        if !prefix.contains("/Playlists/") && !prefix.contains("/Users/") {
            return Some(format!("{}/Users/{uid}/Items", prefix.trim_end_matches('/')));
        }
        return None;
    }
    if let Some(prefix) = path.strip_suffix("/UserViews") {
        return Some(format!("{}/Users/{uid}/Views", prefix.trim_end_matches('/')));
    }
    for (from, to) in [
        ("/UserFavoriteItems/", "FavoriteItems"),
        ("/UserPlayedItems/", "PlayedItems"),
    ] {
        if let Some(idx) = path.rfind(from) {
            let rest = &path[idx + from.len()..];
            if !rest.is_empty() {
                return Some(format!(
                    "{}/Users/{uid}/{to}/{rest}",
                    path[..idx].trim_end_matches('/')
                ));
            }
        }
    }
    if let Some(idx) = path.rfind("/Items/") {
        let base = &path[..idx];
        let rest = &path[idx + "/Items/".len()..];
        if !rest.is_empty()
            && !rest.contains('/')
            && !base.contains("/Playlists/")
            && !base.ends_with("/Playlists")
            && !base.contains("/Users/")
        {
            return Some(format!(
                "{}/Users/{uid}/Items/{rest}",
                base.trim_end_matches('/')
            ));
        }
    }
    None
}

pub fn collapse_emby_query_params(url: &mut Url) {
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let mut out: Vec<(String, String)> = Vec::with_capacity(pairs.len());
    let mut changed = false;
    for (k, v) in pairs {
        if EMBY_COMMA_KEYS.iter().any(|c| c.eq_ignore_ascii_case(&k))
            && let Some((_, existing)) = out.iter_mut().find(|(ek, _)| ek.eq_ignore_ascii_case(&k))
        {
            if !existing.is_empty() && !v.is_empty() {
                existing.push(',');
            }
            existing.push_str(&v);
            changed = true;
            continue;
        }
        out.push((k, v));
    }
    if changed {
        let mut q = url.query_pairs_mut();
        q.clear();
        for (k, v) in out {
            q.append_pair(&k, &v);
        }
    }
}
