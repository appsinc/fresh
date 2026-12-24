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

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, row, text};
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
            text(format!("{} / {}", s.screen + 1, screens::SCREENS.len()))
                .font(label_style())
                .color(c(p.text_faint)),
        )
        .child(
            text(screens::title(s.screen))
                .font(label_style())
                .color(c(p.text)),
        )
        .child(row().key("sp").grow(1.0))
        .child(
            text("←/→ screen · T theme")
                .font(label_style())
                .color(c(p.text_faint)),
        )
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

/// Gallery navigation. Nothing here is product behaviour — it exists so the
/// 64 screens can be browsed without rebuilding, and goes away with the
/// gallery itself.
///
/// Split from [`on_key`] so it can be tested: `Tx` needs a live runtime, and
/// a seam that exists only for a test is worse than no test at all.
///
/// Returns true when the key was ours, which is what consumes it.
fn navigate(s: &mut State, key: &Key) -> bool {
    let last = screens::SCREENS.len() - 1;
    match key {
        // Wrapping at both ends matters more than it sounds: F-5 is the last
        // screen and D-01 the first, and they are the two you most want to
        // flip between when checking a token against its use.
        Key::Right | Key::Down => s.screen = if s.screen == last { 0 } else { s.screen + 1 },
        Key::Left | Key::Up => s.screen = if s.screen == 0 { last } else { s.screen - 1 },
        Key::Home => s.screen = 0,
        Key::End => s.screen = last,
        Key::Text(c) if c.eq_ignore_ascii_case("t") => s.dark = !s.dark,
        _ => return false,
    }
    true
}

/// Nothing in the gallery takes focus, so every key arrives here.
fn on_key(s: &mut State, k: &KeyEvent, _: &mut Tx) -> bool {
    navigate(s, &k.key)
}

fn main() {
    rune::run(AppSpec::<State> {
        scenes: SCENES,
        on_key: Some(on_key),
        ..AppSpec::new("CANVAS", (1200.0, 760.0), State::default, view)
    });
}

#[cfg(test)]
mod tests {
    use super::{Key, SCENES, State, navigate, screens::SCREENS};

    /// Both ends wrap. Without this the gallery dead-ends on D-01 and F-5,
    /// which are exactly the two screens worth flipping between.
    #[test]
    fn navigation_wraps_at_both_ends() {
        let last = SCREENS.len() - 1;
        let mut s = State::default();

        assert!(navigate(&mut s, &Key::Left), "left is ours");
        assert_eq!(
            s.screen, last,
            "back from the first screen reaches the last"
        );
        assert!(navigate(&mut s, &Key::Right));
        assert_eq!(
            s.screen, 0,
            "forward from the last screen reaches the first"
        );

        navigate(&mut s, &Key::End);
        assert_eq!(s.screen, last);
        navigate(&mut s, &Key::Home);
        assert_eq!(s.screen, 0);
    }

    /// Every screen is reachable by holding one arrow, and the walk returns
    /// to where it started — an off-by-one in the wrap would strand a screen.
    #[test]
    fn one_arrow_reaches_every_screen() {
        let mut s = State::default();
        let mut seen = vec![false; SCREENS.len()];
        for _ in 0..SCREENS.len() {
            seen[s.screen] = true;
            navigate(&mut s, &Key::Right);
        }
        assert!(seen.iter().all(|&v| v), "an arrow walk missed a screen");
        assert_eq!(s.screen, 0, "the walk came back around");
    }

    #[test]
    fn t_toggles_the_theme_and_unknown_keys_pass_through() {
        let mut s = State::default();
        let dark = s.dark;
        assert!(navigate(&mut s, &Key::Text("T".into())), "upper case too");
        assert_ne!(s.dark, dark);
        assert!(navigate(&mut s, &Key::Text("t".into())));
        assert_eq!(s.dark, dark, "and back");

        let before = (s.screen, s.dark);
        assert!(
            !navigate(&mut s, &Key::Text("q".into())),
            "a key we do not bind must not be consumed"
        );
        assert_eq!((s.screen, s.dark), before, "and must change nothing");
    }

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
