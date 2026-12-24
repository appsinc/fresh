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

/// One headless capture: a scene name and the state it puts the app in.
type Scene = (&'static str, fn(&mut State));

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

/// Expands `(index, key)` into a dark and a light scene per screen.
///
/// `scenes` wants `fn(&mut State)`, so every entry must be a *non-capturing*
/// closure — the index has to be substituted literally, which is why this is a
/// macro and not a loop. `concat!` builds the key at compile time.
macro_rules! scenes {
    ($(($i:expr, $k:literal)),* $(,)?) => {
        &[$(
            (
                concat!($k, "-dark"),
                (|s: &mut State| {
                    s.screen = $i;
                    s.dark = true;
                }) as fn(&mut State),
            ),
            (
                concat!($k, "-light"),
                (|s: &mut State| {
                    s.screen = $i;
                    s.dark = false;
                }) as fn(&mut State),
            ),
        )*]
    };
}

/// Two scenes per screen, so `--snap --scene <key>-<theme>` captures any of the
/// 64 designed screens headlessly. This is what makes the pull-request
/// screenshot rule a command rather than a chore.
///
/// Keep the order identical to [`screens::SCREENS`] — `scenes_match_screens`
/// fails the build's test run if it drifts.
const SCENES: &[Scene] = scenes![
    (0, "d01"),
    (1, "d02"),
    (2, "d03"),
    (3, "d04"),
    (4, "d04b"),
    (5, "d05"),
    (6, "d06"),
    (7, "d07"),
    (8, "d08"),
    (9, "d09"),
    (10, "d10"),
    (11, "d11"),
    (12, "d12"),
    (13, "d13"),
    (14, "d14"),
    (15, "d15"),
    (16, "d16"),
    (17, "d16f"),
    (18, "d17"),
    (19, "d18"),
    (20, "d19"),
    (21, "d20"),
    (22, "d21"),
    (23, "d22"),
    (24, "d23"),
    (25, "d24"),
    (26, "d25"),
    (27, "d26"),
    (28, "d27"),
    (29, "d28"),
    (30, "d29"),
    (31, "d30"),
    (32, "d31"),
    (33, "d32"),
    (34, "d33"),
    (35, "d34"),
    (36, "d35"),
    (37, "d36"),
    (38, "d37"),
    (39, "d47"),
    (40, "d48"),
    (41, "d49"),
    (42, "d50"),
    (43, "d51"),
    (44, "d52"),
    (45, "d53"),
    (46, "d54"),
    (47, "d55"),
    (48, "d56"),
    (49, "d57"),
    (50, "d58"),
    (51, "d59"),
    (52, "d60"),
    (53, "d61"),
    (54, "d62"),
    (55, "d63"),
    (56, "d64"),
    (57, "d65"),
    (58, "d66"),
    (59, "f1"),
    (60, "f2"),
    (61, "f3"),
    (62, "f4"),
    (63, "f5"),
];

fn main() {
    rune::run(AppSpec::<State> {
        scenes: SCENES,
        ..AppSpec::new("CANVAS", (1200.0, 760.0), State::default, view)
    });
}

#[cfg(test)]
mod tests {
    use super::{SCENES, State, screens::SCREENS};

    /// A scene whose index points at the wrong screen silently captures the
    /// wrong screenshot, which is worse than capturing none.
    #[test]
    fn scenes_match_screens() {
        assert_eq!(
            SCENES.len(),
            SCREENS.len() * 2,
            "one dark and one light each"
        );
        for (i, screen) in SCREENS.iter().enumerate() {
            let (dark, light) = (&SCENES[i * 2], &SCENES[i * 2 + 1]);
            assert_eq!(dark.0, format!("{}-dark", screen.0));
            assert_eq!(light.0, format!("{}-light", screen.0));

            let mut s = State::default();
            (dark.1)(&mut s);
            assert_eq!(s.screen, i, "{} points at the wrong screen", dark.0);
            assert!(s.dark);
            (light.1)(&mut s);
            assert_eq!(s.screen, i, "{} points at the wrong screen", light.0);
            assert!(!s.dark);
        }
    }
}
