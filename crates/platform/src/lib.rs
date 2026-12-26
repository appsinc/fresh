//! The `cfg`-gated seam: paths, environment and fetch, with one safe API across
//! macOS, Windows, Linux, browser wasm and Workers wasm.
//!
//! This crate is empty on purpose. Windows and Linux are a rollout step rather
//! than a port (D-026) only while platform-specific code stays confined to the
//! updater, window management, and native menus and shortcuts. That confinement
//! is cheap to hold from the first commit and expensive to retrofit after
//! `#[cfg]` has spread through the shells — so the place for it exists first.
//!
//! Never leak a target-specific type into the public API: callers must not know
//! which target they are on.

#![forbid(unsafe_code)]

pub mod browser;
pub mod secret;

/// Which host the code is running on. Callers branch on behaviour, never on `cfg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    Native,
    Browser,
    Worker,
}

impl Host {
    #[must_use]
    pub const fn current() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self::Native
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self::Browser
        }
    }
}
