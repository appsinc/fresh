//! The native editor shell. macOS at v1; Windows and Linux at v1.1 (D-026).
//!
//! A thin shell: entry point, allocator, native window. Everything else is
//! `client`. It also hosts local MCP (stdio + localhost HTTP) against the
//! in-memory document, serving the same `mcp` crate `api` serves remotely.
//!
//! Right now it proves one thing: Rune opens our window and renders our tokens.
//! The chrome itself arrives with `0013-component-library` and the screens with
//! `0013-screen-gallery`. No app logic lands here — reaching for state means it
//! belongs in `client`.

#![forbid(unsafe_code)]

use rune::tok::{self, type_};
use rune::{AppSpec, Cx, El, col, el, row, text};

/// Throwaway. The real one arrives with `crates/client`; this exists so the shell
/// has something to render while `doc` and `crdt` are still blocked on their specs.
#[derive(Default)]
struct State {
    dark: bool,
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(s.dark);

    let title = text("CANVAS").font(type_::TITLE).color(t.text);
    let sub = text(if s.dark { "dark" } else { "light" })
        .font(type_::BODY)
        .color(t.text_secondary);

    // Three panes, the shape every editor screen uses: rail, canvas, inspector
    // (docs/specs/0013-design-conventions.md). Proportions only — not the chrome.
    let pane = |w: f32, fill| el().size(w, 180.0).radius(8.0).fill(fill);
    let frame = row()
        .gap(8.0)
        .child(pane(60.0, t.card))
        .child(pane(200.0, t.control_track))
        .child(pane(70.0, t.card));

    col()
        .w_full()
        .h_full()
        .center()
        .gap(14.0)
        .fill(t.bg)
        .child(title)
        .child(sub)
        .child(frame)
}

fn main() {
    rune::run(AppSpec::<State> {
        // `--scene dark` / `--scene light` so headless --snap can capture both
        // themes, which is what the pull-request rule in AGENTS.md needs.
        scenes: &[
            ("dark", |s: &mut State| s.dark = true),
            ("light", |s: &mut State| s.dark = false),
        ],
        ..AppSpec::new("CANVAS", (420.0, 320.0), State::default, view)
    });
}
