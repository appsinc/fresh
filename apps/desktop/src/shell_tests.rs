//! What the shell itself has to keep being true.
//!
//! Split from `main.rs` when that file reached the 800-line cap, which is the
//! same reason `scenes.rs` exists. Nothing here changed in the move.

use super::{Handled, State, navigate, scenes::SCENES, screens::SCREENS, theme};
use crate::shell_view::{STAGE_H, STAGE_W};
use rune::Key;
use ui::tokens::container;

/// **The window may never be made shorter than the rail's foot needs.**
///
/// The account row is how a person reaches Settings and signs out, and it is
/// the last thing in the rail — so it is the first thing to leave the screen
/// when the window shrinks. It did: a long file list made the content column
/// taller than the window, the rail stretched with it, and the foot was drawn
/// below the bottom edge where nothing shows it is missing.
///
/// `chrome::rail_docked` makes the foot unscrollable; this keeps the window
/// from shrinking under it. Both are needed — the first stops a long list
/// from pushing it off, the second stops a drag of the window corner.
#[test]
fn the_window_floor_leaves_room_for_the_rails_foot() {
    let (w, h) = crate::shell_view::FLOOR;
    assert!(
        h >= TAB_BAR_H + container::RAIL_DOCK,
        "a {h}pt window cannot show a {}pt rail foot under a {TAB_BAR_H}pt tab bar",
        container::RAIL_DOCK,
    );
    assert!(
        w > container::RAIL,
        "a {w}pt window is all rail and no content",
    );
}

/// The tab bar sits above the body, so its height is part of what the floor
/// has to account for. Named here rather than inlined so the assertion above
/// reads as the arithmetic it is.
const TAB_BAR_H: f32 = 36.0;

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

/// The window has to be exactly the size every screen was drawn at.
///
/// **This is what makes a capture comparable to an artboard at all.** It used
/// to be 22px taller, to carry a caption strip above a 1440 x 900 stage, which
/// was right for the gallery and wrong for the live editor: the editor fills
/// its window, so its captures came out 1440 x 922 and could only be laid over
/// an artboard by someone subtracting the difference in their head.
#[test]
fn the_window_is_the_artboard_size() {
    // The numbers the artboards are drawn at. If a screen ever needs a
    // different size, the artboard moves first and this follows it.
    assert_eq!((STAGE_W, STAGE_H), (1440.0, 900.0));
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
        // **No capture may read a person's keychain or reach the network.**
        //
        // Each `--scene` run is the bare, unsigned `target/debug/desktop`, and
        // launching it ran `resume`, which reads the refresh token. An unsigned
        // binary gets a new code signature on every build, so macOS cannot match
        // a stored ACL and "Always Allow" never sticks — fourteen captures became
        // fourteen keychain password prompts, every time the goldens were taken.
        // The old assertion covered `splash*` and `signin*` only, which is how the
        // `home*` scenes walked straight past it.
        assert!(
            !s.auth_auto,
            "{key} must not resume: a capture that reads the keychain prompts the \
             person running it, and one that reaches the network is not reproducible"
        );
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
            "scale-dark" | "scale-light" => {
                assert!(s.canvas && !s.live, "{key} is the canvas surface");
                assert!(s.scale_file, "{key} draws the 10k file, not the demo grid");
            }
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

// --- the landing (D-086) ----------------------------------------------------

use super::{Place, api, home};

/// A file as the API returns one.
fn file(id: &str, name: &str) -> api::FileRow {
    api::FileRow {
        id: id.to_owned(),
        name: name.to_owned(),
        project: Some("fold_1".to_owned()),
        updated_at: 1_798_000_000,
    }
}

/// An API that cannot answer, so nothing here reaches a network.
///
/// Port 1 on loopback: a real address with nothing behind it, which is the
/// offline case the editor is built to treat as ordinary.
fn offline_api() -> api::Api {
    api::Api::at("http://127.0.0.1:1", "a-test-token")
}

/// A shell that has a session, as it is the moment sign-in finishes.
fn signed_in() -> State {
    State {
        api: Some(offline_api()),
        ..State::default()
    }
}

#[test]
fn opening_a_file_leaves_the_gate_and_lands_on_the_canvas() {
    // D-086 in one assertion: what follows sign-in is a document, not a
    // dashboard and not the screen that asked you to sign in.
    let mut s = signed_in();
    assert!(s.signin, "the app opens on the gate");

    s.open(file("file_1", "Inventive quartz"));

    assert!(!s.signin, "the gate is cleared by opening a file");
    assert!(s.live, "and the live editor is what shows");
    assert_eq!(s.place, Place::Editor);
    assert_eq!(
        s.file.as_ref().map(|f| f.name.as_str()),
        Some("Inventive quartz")
    );
}

#[test]
fn an_opened_file_starts_empty_for_the_room_to_fill() {
    // Not seeded: what is in the file is whatever the room says is in it, and
    // opening on a local fixture would show somebody else's artwork for a
    // frame before it was replaced.
    let mut s = signed_in();
    let seeded = s.doc.editor.document().nodes().len();
    assert!(seeded > 0, "the local document has something in it");

    s.open(file("file_1", "Unique zenith"));

    assert_eq!(
        s.doc.editor.document().nodes().len(),
        0,
        "the opened document is the server's, not the one we left"
    );
    // And the agent sees the same thing the designer does — an MCP mount still
    // serving the previous file would be a second, stale copy (D-020).
    assert!(
        s.agent.drain().is_empty(),
        "nothing from the previous document is staged for the new one"
    );
}

#[test]
fn the_document_socket_is_the_one_the_file_names() {
    let mut s = signed_in();
    s.open(file("file_7", "Optimistic castle"));

    assert_eq!(
        s.doc.url(),
        "ws://127.0.0.1:1/files/file_7/document",
        "the editor must open the room for the file it says it opened"
    );
    // Nothing is listening there, which is the offline case and not a failure
    // state: the editor works and the queue stands.
    assert!(!sync::Transport::is_open(s.doc.transport_mut()));
}

#[test]
fn d_moves_between_the_editor_and_the_dashboard() {
    let mut s = signed_in();
    s.open(file("file_1", "Inventive quartz"));

    assert_ne!(
        navigate(&mut s, &Key::Text("d".into())),
        Handled::No,
        "d is ours"
    );
    assert_eq!(s.place, Place::Dashboard);
    assert_ne!(
        navigate(&mut s, &Key::Text("D".into())),
        Handled::No,
        "upper case too"
    );
    assert_eq!(s.place, Place::Editor);
}

#[test]
fn the_dashboard_is_not_reachable_before_there_is_a_workspace() {
    // An empty screen pretending to be a product is worse than no screen.
    let mut s = State::default();
    assert_eq!(s.place, Place::Editor);
    navigate(&mut s, &Key::Text("d".into()));
    assert_eq!(s.place, Place::Editor, "no account, no dashboard");
}

#[test]
fn a_project_filters_the_files_it_contains() {
    let mut s = State {
        workspace: api::Workspace {
            me: api::Me::default(),
            projects: vec![
                api::Project {
                    id: "fold_1".into(),
                    name: "Drafts".into(),
                },
                api::Project {
                    id: "fold_2".into(),
                    name: "Marketing".into(),
                },
            ],
            files: vec![
                file("file_1", "Inventive quartz"),
                api::FileRow {
                    id: "file_2".into(),
                    name: "Unique zenith".into(),
                    project: Some("fold_2".into()),
                    updated_at: 1_798_000_000,
                },
            ],
        },
        ..State::default()
    };

    assert_eq!(
        home::visible(&s).len(),
        2,
        "all files, with no project chosen"
    );
    s.project = Some("fold_2".into());
    let shown = home::visible(&s);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].name, "Unique zenith");
}
