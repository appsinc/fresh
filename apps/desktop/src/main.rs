//! The native editor shell. macOS at v1; Windows and Linux at v1.1 (D-026).
//!
//! A thin shell: entry point, allocator, native window. Everything else is
//! `client`. It also hosts local MCP (stdio + localhost HTTP) against the
//! in-memory document, serving the same `mcp` crate `api` serves remotely.
//!
//! Right now it renders the component gallery, which is how the primitives in
//! `crates/ui` get reviewed against their F-4 artboards. The real screens arrive
//! with `0013-screen-gallery`.
//!
//! No app logic lands here — reaching for state means it belongs in `client`.

#![forbid(unsafe_code)]

use rune::{AppSpec, Cx, El, col, row, text};
use ui::control::{Emphasis, button, chip, field, section, toggle, tree_row};
use ui::tokens::{Palette, fixed, space};

/// Throwaway. The real one arrives with `crates/client`; this exists so the
/// gallery has something to render while `doc` and `crdt` are still blocked.
#[derive(Default)]
struct State {
    dark: bool,
}

fn swatch(p: Palette) -> rune::Color {
    rune::Color::srgba_u8(p.bg.r, p.bg.g, p.bg.b, p.bg.a)
}

fn label(t: &str, p: Palette) -> El {
    text(t)
        .font(ui::control::label_style())
        .color(rune::Color::srgba_u8(
            p.text_faint.r,
            p.text_faint.g,
            p.text_faint.b,
            p.text_faint.a,
        ))
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let p = Palette::new(s.dark);
    let accent = fixed::SELECT;

    let buttons = row()
        .gap(space::S4)
        .center_y()
        .child(button("b-primary", "New file", Emphasis::Primary, p))
        .child(button("b-secondary", "Share", Emphasis::Secondary, p))
        .child(button("b-ghost", "Cancel", Emphasis::Ghost, p));

    let fields = row()
        .gap(space::S4)
        .center_y()
        .child(field("f-empty", "", "Search", false, p))
        .child(field("f-focus", "checkout", "Search", true, p));

    let bits = row()
        .gap(space::S5)
        .center_y()
        .child(chip("c-pro", "Pro", accent, p))
        .child(toggle("t-on", true, "Snap to pixel", p))
        .child(toggle("t-off", false, "Reduce motion", p));

    let tree = col()
        .gap(space::S1)
        .child(tree_row("r-0", "Checkout page", 0, false, p))
        .child(tree_row("r-1", "Header", 1, false, p))
        .child(tree_row("r-2", "Order summary", 1, true, p))
        .child(tree_row("r-3", "Totals", 2, false, p));

    col()
        .w_full()
        .h_full()
        .gap(space::S6)
        .padding(space::S8)
        .fill(swatch(p))
        .child(
            text(if s.dark {
                "CANVAS — components · dark"
            } else {
                "CANVAS — components · light"
            })
            .font(ui::control::title_style())
            .color(rune::Color::srgba_u8(
                p.text.r, p.text.g, p.text.b, p.text.a,
            )),
        )
        .child(label("BUTTONS", p))
        .child(buttons)
        .child(label("FIELDS", p))
        .child(fields)
        .child(label("CHIP · TOGGLES", p))
        .child(bits)
        .child(label("LAYER ROWS", p))
        .child(section("s-layers", "LAYERS", p, tree))
}

fn main() {
    rune::run(AppSpec::<State> {
        // --scene dark|light so headless --snap captures both themes, which is
        // what the pull-request rule in AGENTS.md needs.
        scenes: &[
            ("dark", |s: &mut State| s.dark = true),
            ("light", |s: &mut State| s.dark = false),
        ],
        ..AppSpec::new("CANVAS", (560.0, 520.0), State::default, view)
    });
}
