//! The browser editor shell: Rune compiled to `wasm32`, painting one
//! `<canvas data-rune-canvas>`.
//!
//! The counterpart of `apps/desktop` — same `client`, different host. This is a
//! build artifact, not a service: `apps/site` serves the bundle it produces.
//!
//! Rune grades its web GPU path experimental and falls back to the stable CPU
//! renderer where WebGPU is absent, so the editor degrades rather than breaks
//! (D-025).

#![forbid(unsafe_code)]
