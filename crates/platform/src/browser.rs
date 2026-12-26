//! Hand a URL to whatever browser the person actually uses.
//!
//! Sign-in happens in the system browser, not an embedded webview: the user
//! must be able to see the address bar they are typing a password into, and an
//! embedded view can read what they type. That is the whole argument for
//! RFC 8252's "external user-agent", and it is why this is a seam rather than
//! a window we own.

use core::fmt;

/// The URL could not be handed over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenError(String);

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "could not open a browser: {}", self.0)
    }
}

impl core::error::Error for OpenError {}

/// Open `url` in the user's default browser.
///
/// Returns once the browser has been *launched*, not once the user has done
/// anything — the caller waits on its own redirect, never on this.
pub fn open(url: &str) -> Result<(), OpenError> {
    imp::open(url)
}

#[cfg(target_os = "macos")]
mod imp {
    use super::OpenError;
    pub(super) fn open(url: &str) -> Result<(), OpenError> {
        run("open", &[url])
    }
    pub(super) fn run(bin: &str, args: &[&str]) -> Result<(), OpenError> {
        std::process::Command::new(bin)
            .args(args)
            .spawn()
            .map(|_| ())
            .map_err(|e| OpenError(e.to_string()))
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::OpenError;
    pub(super) fn open(url: &str) -> Result<(), OpenError> {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map(|_| ())
            .map_err(|e| OpenError(e.to_string()))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::OpenError;
    pub(super) fn open(url: &str) -> Result<(), OpenError> {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| OpenError(e.to_string()))
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::OpenError;
    pub(super) fn open(_url: &str) -> Result<(), OpenError> {
        Err(OpenError("no browser to open from wasm".to_owned()))
    }
}
