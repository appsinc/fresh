//! Thin browser shell (`wasm32-unknown-unknown`) over the shared `crates/app`
//! crate (D-105).
//!
//! Runs the exact same login, signup, onboarding, dashboard, 6 creative editor
//! modes, GPU canvas, presentation, comments, share modal, export, import,
//! settings, team, and billing screens as the native desktop app.

#![forbid(unsafe_code)]

/// Browser entry point invoked automatically by `wasm-bindgen` on module init.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    app::run();
}

/// Shared entry point reference so native `cargo test -p web` verifies linkage
/// to `crates/app` without launching a GUI window.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn entry() -> fn() {
    app::run
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #[test]
    fn web_shell_links_shared_app_entry() {
        let shell_entry: fn() = super::entry();
        let app_entry: fn() = app::run;
        assert!(core::ptr::fn_addr_eq(shell_entry, app_entry));
    }
}
