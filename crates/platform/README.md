# crates/platform

The `cfg`-gated seam. Paths, environment, fetch — one safe API across macOS, Windows,
Linux, browser wasm and Workers wasm.

## Why this exists before there is anything in it

Windows and Linux are a **rollout step rather than a port** (D-026) only while
platform-specific code is confined to three places: the updater, window management, and
native menus and shortcuts. That confinement is cheap to hold from the first commit and
expensive to retrofit after `#[cfg]` has spread through the shells.

So this crate exists on day one, empty, as the place that code has to go.

## Contract

- **Never leak a target-specific type into the public API.** Callers must not know which
  target they are on.
- `#[cfg(not(target_arch = "wasm32"))]` lives here, not scattered through `client` or the
  shells.
- Any `unsafe` for OS FFI is allowlisted in `Cargo.toml` and audited in review. Everything
  else is `#![forbid(unsafe_code)]`.
