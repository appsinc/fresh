//! Strict CORS origin allow-list for `apps/api`.
//!
//! Pure and independent of the Worker runtime so every boundary rule is unit
//! tested without workerd.
//!
//! Rules:
//! - Always allow the configured `APP_URL` origin (default
//!   `https://app.freshdesign.ai`).
//! - Allow `http://127.0.0.1:8800` and `http://localhost:8800` ONLY when
//!   `API_RESOURCE` or `AUTH_URL` points at localhost (`127.0.0.1` or
//!   `localhost`).
//! - Never emit `*`, never allow `view.freshdesign.ai` or arbitrary origins.

/// Default browser editor origin when `APP_URL` is unset.
const DEFAULT_APP_URL: &str = "https://app.freshdesign.ai";

/// Methods the browser editor uses against `apps/api`.
pub(crate) const ALLOW_METHODS: &str = "GET, POST, PATCH, PUT, DELETE, OPTIONS";

/// Request headers the browser editor sends to `apps/api`.
pub(crate) const ALLOW_HEADERS: &str = "authorization, content-type";

/// Preflight cache lifetime in seconds.
pub(crate) const MAX_AGE: &str = "600";

const LOCAL_WEB_ORIGINS: [&str; 2] = ["http://127.0.0.1:8800", "http://localhost:8800"];

/// Check whether `origin` is permitted for the given Worker environment vars.
///
/// Returns the exact allow-listed origin to echo in
/// `Access-Control-Allow-Origin`, or `None` when the origin must be refused.
#[must_use]
pub(crate) fn allowed_origin<'a>(
    origin: &'a str,
    app_url: Option<&str>,
    api_resource: Option<&str>,
    auth_url: Option<&str>,
) -> Option<&'a str> {
    let origin = origin.trim();
    if origin.is_empty() || origin == "*" {
        return None;
    }

    let configured = app_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_APP_URL);
    if normalize_origin(configured) == Some(origin) {
        return Some(origin);
    }

    let local_stack =
        api_resource.is_some_and(points_to_localhost) || auth_url.is_some_and(points_to_localhost);
    if local_stack && LOCAL_WEB_ORIGINS.contains(&origin) {
        return Some(origin);
    }

    None
}

/// Merge `Origin` into an existing `Vary` header value without duplicating it.
#[must_use]
pub(crate) fn merge_vary(existing: Option<&str>) -> String {
    match existing.map(str::trim).filter(|s| !s.is_empty()) {
        None => "Origin".to_string(),
        Some(value) => {
            if value
                .split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("origin"))
            {
                value.to_string()
            } else {
                format!("{value}, Origin")
            }
        }
    }
}

/// Extract `scheme://authority` from a URL string (stripping any path/query).
fn normalize_origin(raw: &str) -> Option<&str> {
    let rest = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))?;
    let scheme_len = raw.len() - rest.len();
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if authority_end == 0 {
        return None;
    }
    Some(&raw[..scheme_len + authority_end])
}

/// True when any comma-separated URL in `value` has host `localhost` or
/// `127.0.0.1`.
fn points_to_localhost(value: &str) -> bool {
    value.split(',').any(|entry| {
        let trimmed = entry.trim();
        let Some(rest) = trimmed
            .strip_prefix("http://")
            .or_else(|| trimmed.strip_prefix("https://"))
        else {
            return false;
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = authority.split(':').next().unwrap_or("");
        host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROD_API: Option<&str> =
        Some("https://api.freshdesign.ai,https://api.freshdesign.ai/mcp");
    const PROD_AUTH: Option<&str> = Some("https://auth.freshdesign.ai");
    const PROD_APP: Option<&str> = Some("https://app.freshdesign.ai");

    #[test]
    fn allows_production_app_origin_by_default_and_when_configured() {
        assert_eq!(
            allowed_origin("https://app.freshdesign.ai", None, PROD_API, PROD_AUTH),
            Some("https://app.freshdesign.ai")
        );
        assert_eq!(
            allowed_origin("https://app.freshdesign.ai", PROD_APP, PROD_API, PROD_AUTH),
            Some("https://app.freshdesign.ai")
        );
        assert_eq!(
            allowed_origin(
                "https://app.freshdesign.ai",
                Some("https://app.freshdesign.ai/"),
                PROD_API,
                PROD_AUTH
            ),
            Some("https://app.freshdesign.ai")
        );
    }

    #[test]
    fn refuses_view_origin_and_third_party_origins() {
        for bad in [
            "https://view.freshdesign.ai",
            "https://freshdesign.ai",
            "https://evil.example",
            "https://app.freshdesign.ai.evil.example",
            "http://app.freshdesign.ai",
            "*",
            "null",
            "",
        ] {
            assert_eq!(
                allowed_origin(bad, PROD_APP, PROD_API, PROD_AUTH),
                None,
                "origin must be refused: {bad}"
            );
        }
    }

    #[test]
    fn refuses_localhost_against_production_stack() {
        for local in ["http://127.0.0.1:8800", "http://localhost:8800"] {
            assert_eq!(
                allowed_origin(local, PROD_APP, PROD_API, PROD_AUTH),
                None,
                "localhost must be refused against prod: {local}"
            );
        }
    }

    #[test]
    fn refuses_spoofed_localhost_in_auth_url() {
        assert_eq!(
            allowed_origin(
                "http://localhost:8800",
                PROD_APP,
                PROD_API,
                Some("https://localhost.evil.example")
            ),
            None
        );
    }

    #[test]
    fn allows_local_web_origins_only_against_local_stack() {
        let local_api = Some("http://localhost:8788,http://localhost:8788/mcp");
        let local_auth = Some("http://127.0.0.1:8787");

        for local in ["http://127.0.0.1:8800", "http://localhost:8800"] {
            assert_eq!(
                allowed_origin(local, PROD_APP, local_api, PROD_AUTH),
                Some(local)
            );
            assert_eq!(
                allowed_origin(local, PROD_APP, PROD_API, local_auth),
                Some(local)
            );
        }
        // Still refuses view and arbitrary origins even on a local stack.
        assert_eq!(
            allowed_origin(
                "https://view.freshdesign.ai",
                PROD_APP,
                local_api,
                local_auth
            ),
            None
        );
        assert_eq!(
            allowed_origin("http://localhost:9999", PROD_APP, local_api, local_auth),
            None
        );
    }

    #[test]
    fn merge_vary_preserves_existing_values_without_duplicates() {
        assert_eq!(merge_vary(None), "Origin");
        assert_eq!(merge_vary(Some("")), "Origin");
        assert_eq!(
            merge_vary(Some("Accept-Encoding")),
            "Accept-Encoding, Origin"
        );
        assert_eq!(merge_vary(Some("Origin")), "Origin");
        assert_eq!(
            merge_vary(Some("Accept-Encoding, origin")),
            "Accept-Encoding, origin"
        );
    }
}
