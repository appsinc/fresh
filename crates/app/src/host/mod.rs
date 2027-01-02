//! Target-architecture host seam for the shared `crates/app` crate (D-105).
//!
//! Isolates the handful of platform differences between native desktop
//! (macOS, Windows, Linux) and browser `wasm32-unknown-unknown`:
//! clock, async HTTP, WebSockets, storage, OAuth redirect, and file I/O.

#[cfg(target_arch = "wasm32")]
pub(crate) mod auth_web;
pub(crate) mod fs_io;
pub(crate) mod http;
pub(crate) mod socket;
#[cfg(target_arch = "wasm32")]
pub(crate) mod storage_web;

/// Current Unix timestamp in whole seconds.
#[must_use]
pub(crate) fn now_secs() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }
    #[cfg(target_arch = "wasm32")]
    {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            (js_sys::Date::now() / 1000.0).max(0.0) as u64
        }
    }
}

/// Current Unix timestamp in milliseconds.
#[must_use]
pub(crate) fn now_millis() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64)
    }
    #[cfg(target_arch = "wasm32")]
    {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            js_sys::Date::now().max(0.0) as u64
        }
    }
}

/// Read an endpoint override from the environment (native) or query string (web),
/// falling back to `default`.
#[must_use]
pub(crate) fn env_or(key: &str, default: &str) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var(key).unwrap_or_else(|_| default.to_owned())
    }
    #[cfg(target_arch = "wasm32")]
    {
        let query_key = match key {
            "FRESH_API_URL" => "api",
            "FRESH_AUTH_URL" => "auth",
            "FRESH_VIEW_URL" => "view",
            other => other,
        };
        query_param(query_key).unwrap_or_else(|| default.to_owned())
    }
}

/// Read one query parameter from `window.location.search` on wasm32.
#[cfg(target_arch = "wasm32")]
pub(crate) fn query_param(key: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    let params = web_sys::UrlSearchParams::new_with_str(&search).ok()?;
    params.get(key)
}

/// Open an external URL in the user's browser (native) or a new tab (web).
pub(crate) fn open_external_url(url: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = platform::browser::open(url);
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(window) = web_sys::window() {
            let _ = window.open_with_url_and_target(url, "_blank");
        }
    }
}

/// Emit a diagnostic warning to stderr (native) or the browser console (web).
pub(crate) fn log_warn(message: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        eprintln!("{message}");
    }
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::console::warn_1(&message.into());
    }
}
