//! The browser editor shell: Rune compiled to `wasm32`, painting one
//! `<canvas data-rune-canvas>`.
//!
//! The counterpart of `apps/desktop` — **same `client`, different host.** This
//! is a build artifact, not a service: `apps/site` serves the bundle it
//! produces.
//!
//! # Neither shell may fork the other
//!
//! Behaviour in one and not the other is a prop, never a second copy. So
//! nothing here draws a layer row or decides what the tree contains: the view
//! model is [`client::tree::rows`] and the components are `ui::control`'s, both
//! of which the desktop uses for the same screen.
//!
//! What the two shells cannot share yet is the **editor screen itself**, which
//! lives in `apps/desktop/src/screens/` — a binary, so it cannot be imported.
//! Moving it into a library is `apps/desktop`'s call to make, and until then
//! this shell renders the document from the shared parts rather than copying
//! the screen. See the crate README.
//!
//! # The GPU path
//!
//! Rune grades its web GPU path experimental and **a single build already falls
//! back to `CpuPainter` when WebGPU is unavailable** — the retired WebGL2
//! renderer means there is no second variant to build (D-025). The editor
//! degrades rather than breaks, and nothing here has to choose.

#![forbid(unsafe_code)]

mod document;
mod view;

use rune::AppSpec;

/// The shell's state.
///
/// One field, deliberately. This slice opens a document and renders it; editing
/// is the next one, and a state that already carried editing concerns would be
/// a shell with behaviour the desktop does not have.
#[derive(Debug)]
pub struct State {
    pub editor: client::Editor,
}

impl Default for State {
    fn default() -> Self {
        Self {
            editor: document::seeded(),
        }
    }
}

/// The browser entry point.
///
/// `rune::run` is the same call `apps/desktop` makes. That is the point: the
/// host differs, the app does not.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    rune::run(AppSpec::new(
        "Fresh",
        (1200.0, 760.0),
        State::default,
        view::view,
    ));
}
