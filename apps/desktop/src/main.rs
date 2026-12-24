//! The native editor shell. macOS at v1; Windows and Linux at v1.1 (D-026).
//!
//! A thin shell: entry point, allocator, native window, and the screen gallery
//! that renders what is designed in the Paper file. Everything it draws comes
//! from `crates/ui`; everything it will eventually *do* belongs in `client`.
//!
//! The screens are static renders. Making them work is `0013-screen-gallery`'s
//! successor — right now the point is to see them, in both themes, natively.

#![forbid(unsafe_code)]

mod screens;

use rune::{AppSpec, Cx, El, col, row, text};
use ui::c;
use ui::control::{body_style, label_style};
use ui::tokens::{Palette, space};

/// Throwaway. Real state arrives with `crates/client`.
#[derive(Default)]
struct State {
    dark: bool,
    screen: usize,
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let p = Palette::new(s.dark);

    // A thin strip naming what you are looking at, so a screenshot is
    // self-describing in a pull request.
    let caption = row()
        .key("caption")
        .w_full()
        .h(22.0)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .fill(c(p.canvas))
        .child(
            text(screens::title(s.screen))
                .font(label_style())
                .color(c(p.text_faint)),
        )
        .child(row().key("sp").grow(1.0))
        .child(
            text(if s.dark { "dark" } else { "light" })
                .font(body_style())
                .color(c(p.text_faint)),
        );

    col()
        .key("gallery")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .child(caption)
        .child(
            row()
                .key("stage")
                .w_full()
                .grow(1.0)
                .child(screens::nth(s.screen, p)),
        )
}

fn main() {
    // One scene per screen per theme, so `--snap --scene <name>` captures any of
    // them headlessly. This is what makes the pull-request screenshot rule a
    // command rather than a chore.
    const SCENES: &[(&str, fn(&mut State))] = &[
        ("d16-dark", |s| {
            s.screen = 0;
            s.dark = true
        }),
        ("d16-light", |s| {
            s.screen = 0;
            s.dark = false
        }),
        ("d15-dark", |s| {
            s.screen = 1;
            s.dark = true
        }),
        ("d15-light", |s| {
            s.screen = 1;
            s.dark = false
        }),
        ("d16f-dark", |s| {
            s.screen = 2;
            s.dark = true
        }),
        ("d16f-light", |s| {
            s.screen = 2;
            s.dark = false
        }),
        ("d06-dark", |s| {
            s.screen = 3;
            s.dark = true
        }),
        ("d06-light", |s| {
            s.screen = 3;
            s.dark = false
        }),
        ("d07-dark", |s| {
            s.screen = 4;
            s.dark = true
        }),
        ("d07-light", |s| {
            s.screen = 4;
            s.dark = false
        }),
        ("d13-dark", |s| {
            s.screen = 5;
            s.dark = true
        }),
        ("d13-light", |s| {
            s.screen = 5;
            s.dark = false
        }),
        ("d01-dark", |s| {
            s.screen = 6;
            s.dark = true
        }),
        ("d01-light", |s| {
            s.screen = 6;
            s.dark = false
        }),
        ("d04-dark", |s| {
            s.screen = 7;
            s.dark = true
        }),
        ("d04-light", |s| {
            s.screen = 7;
            s.dark = false
        }),
    ];

    rune::run(AppSpec::<State> {
        scenes: SCENES,
        ..AppSpec::new("CANVAS", (1200.0, 760.0), State::default, view)
    });
}
