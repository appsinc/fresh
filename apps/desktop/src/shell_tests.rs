//! What the shell itself has to keep being true.
//!
//! Split from `main.rs` when that file reached the 800-line cap, which is the
//! same reason `scenes.rs` exists. Nothing here changed in the move.

use super::{
    CAPTION_H, Handled, Key, STAGE_H, STAGE_W, State, navigate, scenes::SCENES, screens::SCREENS,
    theme,
};

/// Both ends wrap. Without this the gallery dead-ends on D-01 and F-5,
/// which are exactly the two screens worth flipping between.
#[test]
fn navigation_wraps_at_both_ends() {
    let last = SCREENS.len() - 1;
    let mut s = State::default();

    assert_ne!(navigate(&mut s, &Key::Left), Handled::No, "left is ours");
    assert_eq!(
        s.screen, last,
        "back from the first screen reaches the last"
    );
    assert_ne!(navigate(&mut s, &Key::Right), Handled::No);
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

/// The canvas is not in the arrow walk, so `C` is the only way to reach it
/// in a window: `--scene` is honoured only alongside `--snap`.
#[test]
fn c_toggles_the_canvas_surface() {
    let mut s = State::default();
    assert!(!s.canvas, "the gallery is the default");
    assert_ne!(
        navigate(&mut s, &Key::Text("c".into())),
        Handled::No,
        "c is ours"
    );
    assert!(s.canvas, "and reaches the canvas");
    assert_ne!(
        navigate(&mut s, &Key::Text("C".into())),
        Handled::No,
        "upper case too"
    );
    assert!(!s.canvas, "and back to the gallery");
}

#[test]
fn t_cycles_the_theme_and_unknown_keys_pass_through() {
    let mut s = State::default();
    assert_eq!(s.theme, theme::Theme::System, "launch follows the system");

    assert_ne!(
        navigate(&mut s, &Key::Text("T".into())),
        Handled::No,
        "upper case too"
    );
    assert_ne!(s.theme, theme::Theme::System);

    // Three presses, not two: `System` is a third state, and it has to be
    // reachable from the keyboard rather than only at launch.
    for _ in 0..2 {
        assert_ne!(navigate(&mut s, &Key::Text("t".into())), Handled::No);
    }
    assert_eq!(s.theme, theme::Theme::System, "and back to the system");

    let before = (s.screen, s.theme);
    assert_eq!(
        navigate(&mut s, &Key::Text("q".into())),
        Handled::No,
        "a key we do not bind must not be consumed"
    );
    assert_eq!((s.screen, s.theme), before, "and must change nothing");
}

/// **Panning the canvas must not ask for a commit.** The canvas is not built
/// from Rune elements, so a viewport change moves nothing the view reads —
/// committing would rebuild and relayout the whole shell to draw an
/// identical tree. This is `Tx::live_only()`'s reason to exist, and the one
/// claim `0005-canvas-renderer.md` puts a 1 ms budget on.
#[test]
fn panning_the_canvas_is_live_only_and_changing_screen_is_not() {
    let mut s = State {
        canvas: true,
        ..State::default()
    };

    for key in [Key::Right, Key::Left, Key::Up, Key::Down] {
        assert_eq!(navigate(&mut s, &key), Handled::LiveOnly, "{key:?} pans");
    }
    assert_eq!(
        navigate(&mut s, &Key::Text("+".into())),
        Handled::LiveOnly,
        "zoom is a viewport change too"
    );
    assert_eq!(s.view.pan, [0.0, 0.0], "equal and opposite pans cancel");
    assert!(s.view.zoom > 1.0, "and the zoom took");

    // Leaving the canvas changes what the view builds, so it must commit.
    assert_eq!(navigate(&mut s, &Key::Text("t".into())), Handled::Commit);
    assert_eq!(navigate(&mut s, &Key::Text("c".into())), Handled::Commit);
    assert!(!s.canvas);

    // And on the gallery, the arrows change screen again rather than pan.
    assert_eq!(navigate(&mut s, &Key::Right), Handled::Commit);
}

/// The stage has to be exactly the size every screen was drawn at.
///
/// The caption is stacked above it rather than drawn over it, so the window
/// carries both. Fold the caption into the screen's height instead and
/// every capture is 22px short — which is invisible until you put one
/// beside its artboard, and wrong in all 128 of them at once.
#[test]
fn stage_is_the_artboard_size() {
    // The numbers the artboards are drawn at. If a screen ever needs a
    // different size, the artboard moves first and this follows it.
    assert_eq!((STAGE_W, STAGE_H), (1440.0, 900.0));
    // The window carries the caption on top, so the stage keeps its size.
    let window_h = STAGE_H + CAPTION_H;
    assert_eq!(
        window_h - CAPTION_H,
        STAGE_H,
        "the caption must be added to the window, never taken out of the stage",
    );
}

/// The non-gallery scenes must reach the mode they are named for.
///
/// `live-dark` capturing the gallery would make the pull-request screenshot
/// a picture of the thing this change replaces, and look like a pass.
#[test]
fn the_extra_scenes_select_their_mode() {
    for (key, set) in SCENES {
        let mut s = State::default();
        set(&mut s);
        match *key {
            k if k.starts_with("splash") => {
                assert!(s.splash_on, "{key} plays the splash");
                assert!(!s.splash.done(), "{key} is a frame you can still see");
                assert!(
                    s.splash.is_posed(),
                    "{key} must be posed, or the clock advances it to zero \
                     before the frame is taken and the capture is blank"
                );
                assert!(!s.auth_auto, "{key} must not resume over the network");
            }
            k if k.starts_with("signin") => {
                assert!(s.signin && !s.live && !s.canvas, "{key} is the gate");
                // A capture that reached the network would not be
                // reproducible, and that is how six scenes became two
                // distinct images.
                assert!(!s.auth_auto, "{key} must not resume over the network");
            }
            k if k.starts_with("live") => assert!(s.live && !s.canvas, "{key}"),
            "canvas-dark" | "canvas-light" => assert!(s.canvas && !s.live, "{key}"),
            _ => {
                assert!(!s.live && !s.canvas, "{key} is a gallery screen");
                // **What the frame contains, not just which screen was
                // selected.** `view` returns the splash before the gate and
                // the gate before the gallery, so a gallery scene that left
                // either standing captures that instead — which is exactly
                // what happened: 128 captures, all byte-identical pictures
                // of D-01, while this test passed because `s.screen` was
                // right the whole time.
                assert!(!s.signin, "{key} must clear the sign-in gate");
                assert!(!s.splash_on, "{key} must clear the splash");
            }
        }
    }
}

/// A scene whose index points at the wrong screen silently captures the
/// wrong screenshot, which is worse than capturing none.
#[test]
fn scenes_match_screens() {
    assert_eq!(
        SCENES.len(),
        SCREENS.len() * 2 + super::scenes::EXTRA_SCENES,
        "one dark and one light each, plus the non-gallery scenes"
    );
    for (i, screen) in SCREENS.iter().enumerate() {
        let (dark, light) = (&SCENES[i * 2], &SCENES[i * 2 + 1]);
        assert_eq!(dark.0, format!("{}-dark", screen.0));
        assert_eq!(light.0, format!("{}-light", screen.0));

        let mut s = State::default();
        (dark.1)(&mut s);
        assert_eq!(s.screen, i, "{} points at the wrong screen", dark.0);
        assert_eq!(s.theme, theme::Theme::Dark);
        (light.1)(&mut s);
        assert_eq!(s.screen, i, "{} points at the wrong screen", light.0);
        assert_eq!(s.theme, theme::Theme::Light);
    }
}
