//! Cache key builders and TTL constants for Last.fm recommendations.

pub const RECOMMENDATIONS_EXPLORE_TTL_SECS: u64 = 3600;
pub const RECOMMENDATIONS_HISTORY_TTL_SECS: u64 = 1800;

fn auth_scope(authenticated: bool) -> &'static str {
    if authenticated { "auth" } else { "anon" }
}

/// Returns the cache key for Explore recommendations scoped by login status.
pub fn recommendations_explore(authenticated: bool) -> String {
    format!("recommendations:{}:explore", auth_scope(authenticated))
}

/// Returns the cache key for history-seeded recommendations scoped by login status.
pub fn recommendations_history(authenticated: bool, fingerprint: &str) -> String {
    format!(
        "recommendations:{}:history:{fingerprint}",
        auth_scope(authenticated)
    )
}
