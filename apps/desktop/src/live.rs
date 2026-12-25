//! Live mode: D-16 driven by a real document.
//!
//! Split from `main.rs` when it crossed the 800-line cap, and the seam is a
//! real one — everything here is about the *editor*, and everything left there
//! is about the gallery that browses 64 static renders.
//!
//! Nothing in this file reaches the document directly. Every key goes through a
//! [`client::Command`] or through undo, because [`client::Editor`] exposes no
//! other way in.

use rune::{El, Key, col, row, text};
use ui::c;
use ui::control::{body_style, label_style};
use ui::tokens::{Palette, space};

use crate::{CAPTION_H, Handled, State, screens};

/// The editing loop, as keys.
///
/// `None` means "not a live-mode key" and lets the gallery handle it, so `t`
/// still flips the theme and `e` still leaves.
///
/// Every one of these goes through a [`client::Command`] or through undo. There
/// is no path from a keypress to the document that skips the command set — the
/// `Editor` does not expose one.
/// Scene setup: the live editor as it opens.
pub(crate) fn scene_live(s: &mut State) {
    s.live = true;
}

/// Scene setup: the live editor after a property has actually been edited.
///
/// Drives [`crate::navigate`] with the same keys a person would press rather
/// than writing the result into the state directly — a scene that set
/// `prop:padding` itself would capture a picture of the document and prove
/// nothing about the command path it is supposed to be showing.
pub(crate) fn scene_edited(s: &mut State) {
    scene_live(s);
    // Up twice: `Button · Primary` is selected, so this lands on `Totals` and
    // shows that selection moves through the flattened tree.
    crate::navigate(s, &Key::Up);
    crate::navigate(s, &Key::Down);
    for _ in 0..3 {
        crate::navigate(s, &Key::Text("]".into()));
    }
}

pub(crate) fn live_key(s: &mut State, key: &Key) -> Option<Handled> {
    use client::tree;

    let rows = tree::rows(&s.editor);
    match key {
        Key::Down | Key::Up => {
            let delta = if matches!(key, Key::Down) { 1 } else { -1 };
            let from = s.editor.selection().key();
            let next = tree::step(&rows, from, delta)?;
            s.editor.selection_mut().select(next);
            Some(Handled::Commit)
        }
        // `[` and `]` nudge the selected node's padding. A real inspector field
        // takes text and that needs focus handling the gallery does not have —
        // this is the smallest honest edit: a property changes, through a
        // command, and undo puts it back.
        Key::Text(c) if c == "[" || c == "]" => {
            let node = s.editor.selection().key()?;
            let current: i32 = s
                .editor
                .document()
                .get(node, PADDING)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let delta = if c == "]" { 1 } else { -1 };
            let next = (current + delta).max(0);
            s.editor
                .run(client::Command::Set {
                    node,
                    key: PADDING.to_string(),
                    value: next.to_string(),
                })
                .ok()?;
            Some(Handled::Commit)
        }
        // `z` and `y` rather than `z` and shift-`z`: `navigate` takes a key
        // and not a `KeyEvent`, deliberately — `Tx` needs a live runtime, so
        // the tested seam is the key alone. Threading modifiers through it to
        // save one letter would cost the tests.
        Key::Text(c) if c.eq_ignore_ascii_case("z") => s.editor.undo().map(|_| Handled::Commit),
        Key::Text(c) if c.eq_ignore_ascii_case("y") => s.editor.redo().map(|_| Handled::Commit),
        _ => None,
    }
}

/// The property `[` and `]` nudge.
pub(crate) const PADDING: &str = "prop:padding";

/// The live editor, under the same caption strip as the gallery.
///
/// Built here rather than in `screens` because it is a function of `State` and
/// every entry in that table is `fn(Palette) -> El`. Keeping the signature is
/// what lets the other 64 stay static renders.
pub(crate) fn live_view(s: &State, p: Palette) -> El {
    col()
        .key("gallery")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .child(
            // Inline like the gallery's and the canvas's, which differ from
            // each other in emphasis and child count. A helper general enough
            // for all three would be contorted, and unifying them would change
            // two screens the fidelity pass has already captured.
            row()
                .key("caption")
                .w_full()
                .h(CAPTION_H)
                .center_y()
                .gap(space::S4)
                .px(space::S5)
                .fill(c(p.canvas))
                .child(text("live").font(label_style()).color(c(p.accent)))
                .child(
                    text("D-16 from a real document")
                        .font(label_style())
                        .color(c(p.text)),
                )
                .child(row().key("sp").grow(1.0))
                .child(
                    text("↑/↓ select · [ ] padding · Z undo · Y redo · E exit")
                        .font(label_style())
                        .color(c(p.text_faint)),
                )
                .child(
                    text(if s.dark { "dark" } else { "light" })
                        .font(body_style())
                        .color(c(p.text_faint)),
                ),
        )
        .child(
            row()
                .key("stage")
                .w_full()
                .grow(1.0)
                .child(screens::editor::live(p, &s.editor)),
        )
}

#[cfg(test)]
mod live_tests {
    use super::{PADDING, State};
    use crate::{Handled, navigate};
    use client::tree;
    use rune::Key;

    /// The loop `paths.md` asks for: select a node, change a property, undo it.
    ///
    /// Driven through `navigate` rather than by calling the editor, because the
    /// claim is that the *keyboard* reaches the document — calling `Editor`
    /// directly would prove only that the engine works, which its own suite
    /// already does.
    fn live() -> State {
        State {
            live: true,
            ..State::default()
        }
    }

    #[test]
    fn the_live_screen_opens_on_the_artboards_selection() {
        let s = live();
        let rows = tree::rows(&s.editor);
        let selected = rows.iter().find(|r| r.selected).expect("a selection");
        assert_eq!(selected.label, "Button · Primary");
    }

    #[test]
    fn down_and_up_move_the_selection_through_the_tree() {
        let mut s = live();
        let before = s.editor.selection().key().expect("a selection");

        assert_eq!(navigate(&mut s, &Key::Down), Handled::Commit);
        let after = s.editor.selection().key().expect("still selected");
        assert_ne!(after, before, "down must move");

        assert_eq!(navigate(&mut s, &Key::Up), Handled::Commit);
        assert_eq!(s.editor.selection().key(), Some(before), "up must return");
    }

    #[test]
    fn selection_movement_clamps_rather_than_wrapping() {
        let mut s = live();
        // Walk to the bottom and keep pressing.
        for _ in 0..40 {
            navigate(&mut s, &Key::Down);
        }
        let bottom = s.editor.selection().key().expect("a selection");
        navigate(&mut s, &Key::Down);
        assert_eq!(s.editor.selection().key(), Some(bottom), "must not wrap");
    }

    #[test]
    fn a_bracket_changes_a_property_and_z_puts_it_back() {
        let mut s = live();
        let node = s.editor.selection().key().expect("a selection");
        let before = s
            .editor
            .document()
            .get(node, PADDING)
            .expect("the seed sets padding")
            .to_string();

        assert_eq!(navigate(&mut s, &Key::Text("]".into())), Handled::Commit);
        let after = s.editor.document().get(node, PADDING).expect("still set");
        assert_ne!(after, before, "the property must change");
        assert!(s.editor.history().can_undo(), "and it must be undoable");

        assert_eq!(navigate(&mut s, &Key::Text("z".into())), Handled::Commit);
        assert_eq!(
            s.editor.document().get(node, PADDING),
            Some(before.as_str()),
            "undo must restore it"
        );
    }

    #[test]
    fn y_redoes_what_z_undid() {
        let mut s = live();
        let node = s.editor.selection().key().unwrap();
        navigate(&mut s, &Key::Text("]".into()));
        let edited = s.editor.document().get(node, PADDING).unwrap().to_string();

        navigate(&mut s, &Key::Text("z".into()));
        navigate(&mut s, &Key::Text("y".into()));
        assert_eq!(
            s.editor.document().get(node, PADDING),
            Some(edited.as_str())
        );
    }

    #[test]
    fn padding_does_not_go_negative() {
        let mut s = live();
        for _ in 0..40 {
            navigate(&mut s, &Key::Text("[".into()));
        }
        let node = s.editor.selection().key().unwrap();
        assert_eq!(s.editor.document().get(node, PADDING), Some("0"));
    }

    #[test]
    fn a_run_of_nudges_is_one_undo_step() {
        // Holding `]` is one gesture. Coalescing is `crates/client`'s, and this
        // asserts the shell actually benefits from it rather than defeating it
        // by routing each key somewhere different.
        let mut s = live();
        for _ in 0..5 {
            navigate(&mut s, &Key::Text("]".into()));
        }
        assert_eq!(s.editor.history().undo_depth(), 1, "five keys, one step");
    }

    #[test]
    fn undo_with_nothing_to_undo_passes_the_key_through() {
        // Otherwise `z` would silently swallow a key the gallery might want.
        let mut s = live();
        assert_eq!(navigate(&mut s, &Key::Text("z".into())), Handled::No);
    }

    #[test]
    fn e_leaves_live_mode_and_the_gallery_keys_work_again() {
        let mut s = live();
        assert_eq!(navigate(&mut s, &Key::Text("e".into())), Handled::Commit);
        assert!(!s.live);
        // Arrows are the gallery's again.
        let screen = s.screen;
        navigate(&mut s, &Key::Down);
        assert_ne!(
            s.screen, screen,
            "down must change screen outside live mode"
        );
    }

    #[test]
    fn the_theme_key_still_works_inside_live_mode() {
        let mut s = live();
        let dark = s.dark;
        assert_eq!(navigate(&mut s, &Key::Text("t".into())), Handled::Commit);
        assert_ne!(s.dark, dark);
        assert!(s.live, "the theme key must not drop out of live mode");
    }

    #[test]
    fn the_gallery_is_untouched_when_live_is_off() {
        let mut s = State::default();
        assert!(!s.live);
        let screen = s.screen;
        navigate(&mut s, &Key::Down);
        assert_ne!(s.screen, screen);
        // And the arrows never reached the document.
        assert!(!s.editor.history().can_undo());
    }
    /// The edited scene must actually differ from the unedited one.
    ///
    /// A setup that silently did nothing would capture two identical
    /// screenshots and read as "before and after", which is worse than
    /// shipping one.
    #[test]
    fn the_edited_scene_really_edited_something() {
        let mut plain = State::default();
        super::scene_live(&mut plain);
        let mut edited = State::default();
        super::scene_edited(&mut edited);

        let node = edited.editor.selection().key().expect("a selection");
        assert_ne!(
            plain.editor.document().get(node, PADDING),
            edited.editor.document().get(node, PADDING),
        );
        assert!(edited.editor.history().can_undo(), "and it is undoable");
    }
}
