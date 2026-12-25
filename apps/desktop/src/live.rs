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

/// Scene setup: the live editor after an edit that reflows the page.
///
/// Drives [`crate::navigate`] with the same keys a person would press rather
/// than writing the result into the state directly — a scene that set the class
/// itself would capture a picture of the document and prove nothing about the
/// command path it exists to show.
///
/// It selects the **page** and widens its gap, because that is an edit whose
/// effect is a reflow: every child below moves. Padding on the button the seed
/// opens with is a real edit and a boring screenshot — the button has no
/// children to push around.
pub(crate) fn scene_edited(s: &mut State) {
    scene_live(s);
    // Up to the top of the tree. It clamps, so overshooting is safe and the
    // count does not have to track the seed's depth.
    for _ in 0..16 {
        crate::navigate(s, &Key::Up);
    }
    crate::navigate(s, &Key::Tab); // Direction -> Gap
    for _ in 0..5 {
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
        // Move the focus down the inspector. A real field takes text and a
        // caret, which needs focus handling the gallery does not have; cycling
        // the focused row is the smallest thing that is still *the* inspector
        // driving the document rather than a demo beside it.
        Key::Tab => {
            s.field = (s.field + 1) % Field::ALL.len();
            Some(Handled::Commit)
        }
        // Previous and next value for the focused field. On a number that is a
        // step; on an enumeration it is the next member. Both are "the control
        // moved one notch", which is what the key means.
        Key::Text(c) if c == "[" || c == "]" => {
            let node = s.editor.selection().key()?;
            let theme = crate::document::theme();
            let forward = c == "]";
            let change = Field::ALL[s.field].step(&s.editor, node, forward, &theme)?;
            let command = client::layout::change(&s.editor, node, change, &theme);
            s.editor.run(command).ok()?;
            s.edits += 1;
            Some(Handled::Commit)
        }
        // Convert to auto layout — `0010-roadmap.md` calls it the most-used
        // command in Figma's equivalent. Silent when the frame already is one,
        // so it cannot push a no-op onto the undo stack.
        Key::Text(c) if c.eq_ignore_ascii_case("a") => {
            let node = s.editor.selection().key()?;
            let command =
                client::layout::to_auto_layout(&s.editor, node, &crate::document::theme())?;
            s.editor.run(command).ok()?;
            s.edits += 1;
            Some(Handled::Commit)
        }
        // `z` and `y` rather than `z` and shift-`z`: `navigate` takes a key
        // and not a `KeyEvent`, deliberately — `Tx` needs a live runtime, so
        // the tested seam is the key alone. Threading modifiers through it to
        // save one letter would cost the tests.
        Key::Text(c) if c.eq_ignore_ascii_case("z") => {
            s.editor.undo()?;
            s.edits += 1;
            Some(Handled::Commit)
        }
        Key::Text(c) if c.eq_ignore_ascii_case("y") => {
            s.editor.redo()?;
            s.edits += 1;
            Some(Handled::Commit)
        }
        _ => None,
    }
}

/// One row of D-29's AUTO LAYOUT panel.
///
/// The order is the artboard's, so the focused row and the drawn row are the
/// same row by construction rather than by two lists agreeing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Direction,
    Gap,
    Padding,
    Align,
    Width,
    Height,
}

impl Field {
    pub(crate) const ALL: &'static [Self] = &[
        Self::Direction,
        Self::Gap,
        Self::Padding,
        Self::Align,
        Self::Width,
        Self::Height,
    ];

    /// How far one press of `[` or `]` moves a length, in pixels.
    ///
    /// Four, because every spacing scale in use is a multiple of it, so a step
    /// lands on a token rather than on an arbitrary value most of the time.
    const STEP: f32 = 4.0;

    /// The change this field makes, one notch in `forward`'s direction.
    ///
    /// `None` when there is nothing to change — a frame that is not auto layout
    /// has no direction to cycle, and inventing one would be an edit the user
    /// did not ask for.
    fn step(
        self,
        editor: &client::Editor,
        node: crdt::NodeId,
        forward: bool,
        theme: &doc::theme::Theme,
    ) -> Option<client::layout::Change> {
        use client::layout::Change;
        use doc::layout::{Align, Axis, Dim};

        let parent = client::layout::parent_axis(editor, node, theme);
        let layout = client::layout::layout_of(editor, node, parent, theme);
        if !layout.flex {
            return None;
        }
        let nudge = |value: f32| (value + if forward { Self::STEP } else { -Self::STEP }).max(0.0);

        Some(match self {
            Self::Direction => Change::Direction(cycle(
                &[
                    Axis::Row,
                    Axis::Column,
                    Axis::RowReverse,
                    Axis::ColumnReverse,
                ],
                layout.axis,
                forward,
            )),
            Self::Gap => Change::Gap(nudge(layout.gap.0)),
            Self::Padding => Change::Padding(nudge(layout.padding[0])),
            Self::Align => Change::Align(cycle(
                &[
                    Align::Start,
                    Align::Center,
                    Align::End,
                    Align::Stretch,
                    Align::Baseline,
                ],
                layout.align,
                forward,
            )),
            Self::Width => Change::Size(Dim::Width, size_step(layout.width, forward)),
            Self::Height => Change::Size(Dim::Height, size_step(layout.height, forward)),
        })
    }
}

/// The next member of a closed set, wrapping.
///
/// Wrapping is right here and clamping was right for the layer tree: a set of
/// six alignment keywords has no meaningful "end", and a tree does.
fn cycle<T: PartialEq + Copy>(all: &[T], current: T, forward: bool) -> T {
    let at = all.iter().position(|v| *v == current).unwrap_or(0);
    let next = if forward {
        (at + 1) % all.len()
    } else {
        (at + all.len() - 1) % all.len()
    };
    all[next]
}

/// Hug → Fill → a length, and back.
///
/// Stepping *off* `Fixed` goes to `Hug` rather than to zero, because a fixed
/// size shrinking to nothing is a layer that vanishes, and the control a
/// designer reached for was "stop being fixed".
fn size_step(current: doc::layout::Sizing, forward: bool) -> doc::layout::Sizing {
    use doc::layout::Sizing;
    match (current, forward) {
        (Sizing::Hug, true) => Sizing::Fill,
        (Sizing::Fill, true) => Sizing::Fixed(80.0),
        (Sizing::Fixed(px), true) => Sizing::Fixed(px + Field::STEP),
        (Sizing::Fixed(px), false) if px > Field::STEP => Sizing::Fixed(px - Field::STEP),
        (Sizing::Fixed(_), false) => Sizing::Hug,
        (Sizing::Fill, false) => Sizing::Hug,
        (Sizing::Hug, false) => Sizing::Fill,
    }
}

/// The live editor, under the same caption strip as the gallery.
///
/// Built here rather than in `screens` because it is a function of `State` and
/// every entry in that table is `fn(Palette) -> El`. Keeping the signature is
/// what lets the other 64 stay static renders.
pub(crate) fn live_view(s: &State, p: Palette) -> El {
    col()
        // Keyed as a canvas root so `canvas_host` can find its presented width
        // and derive the point-to-pixel scale. Get this wrong and the canvas
        // draws into a fraction of its slot, which reads as a layout bug.
        .key(crate::canvas_host::LIVE_ROOT_KEY)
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
                    text("↑/↓ layer · ⇥ field · [ ] value · A auto layout · Z undo · Y redo · E exit")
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
                .child(screens::editor::live(p, &s.editor, s.field)),
        )
}

#[cfg(test)]
mod live_tests {
    use super::{Field, State};
    use crate::{Handled, navigate};
    use client::tree;
    use rune::Key;

    /// The selected node's layout, as the inspector reads it.
    fn layout(s: &State) -> doc::Layout {
        let node = s.editor.selection().key().expect("a selection");
        let theme = crate::document::theme();
        let parent = client::layout::parent_axis(&s.editor, node, &theme);
        client::layout::layout_of(&s.editor, node, parent, &theme)
    }

    /// Move the inspector's focus to `field`.
    fn focus(s: &mut State, field: Field) {
        let want = Field::ALL
            .iter()
            .position(|f| *f == field)
            .expect("a field");
        for _ in 0..Field::ALL.len() {
            if s.field == want {
                return;
            }
            navigate(s, &Key::Tab);
        }
        panic!("tab never reached {field:?}");
    }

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
    fn a_bracket_changes_the_focused_field_and_z_puts_it_back() {
        let mut s = live();
        focus(&mut s, Field::Gap);
        let before = layout(&s).gap;

        assert_eq!(navigate(&mut s, &Key::Text("]".into())), Handled::Commit);
        assert_ne!(layout(&s).gap, before, "the gap must change");
        assert!(s.editor.history().can_undo(), "and it must be undoable");

        assert_eq!(navigate(&mut s, &Key::Text("z".into())), Handled::Commit);
        assert_eq!(layout(&s).gap, before, "undo must restore it");
    }

    #[test]
    fn the_focused_field_is_the_one_that_moves() {
        // Two tables — `Field::ALL` and the inspector's rows — have to agree,
        // and the way they stop agreeing is one of them gaining an entry.
        let mut s = live();
        focus(&mut s, Field::Padding);
        let before = layout(&s);
        navigate(&mut s, &Key::Text("]".into()));
        let after = layout(&s);
        assert_ne!(after.padding, before.padding, "padding is focused");
        assert_eq!(after.gap, before.gap, "gap is not");
        assert_eq!(after.axis, before.axis, "nor is direction");
    }

    #[test]
    fn direction_cycles_rather_than_clamping() {
        // A closed set of four has no meaningful end, unlike the layer tree —
        // so this wraps where selection movement deliberately does not.
        let mut s = live();
        focus(&mut s, Field::Direction);
        let start = layout(&s).axis;

        let mut seen = vec![start];
        for _ in 0..4 {
            navigate(&mut s, &Key::Text("]".into()));
            seen.push(layout(&s).axis);
        }

        assert_eq!(seen[4], start, "four presses must come back round");
        let mut distinct = seen[..4].to_vec();
        distinct.dedup();
        assert_eq!(distinct.len(), 4, "and visit all four on the way: {seen:?}");
    }

    #[test]
    fn stepping_back_is_the_inverse_of_stepping_forward() {
        let mut s = live();
        focus(&mut s, Field::Align);
        let before = layout(&s).align;
        navigate(&mut s, &Key::Text("]".into()));
        navigate(&mut s, &Key::Text("[".into()));
        assert_eq!(layout(&s).align, before);
    }

    #[test]
    fn y_redoes_what_z_undid() {
        let mut s = live();
        focus(&mut s, Field::Gap);
        navigate(&mut s, &Key::Text("]".into()));
        let edited = layout(&s).gap;

        navigate(&mut s, &Key::Text("z".into()));
        navigate(&mut s, &Key::Text("y".into()));
        assert_eq!(layout(&s).gap, edited);
    }

    #[test]
    fn padding_does_not_go_negative() {
        let mut s = live();
        focus(&mut s, Field::Padding);
        for _ in 0..40 {
            navigate(&mut s, &Key::Text("[".into()));
        }
        assert_eq!(layout(&s).padding, [0.0; 4]);
    }

    #[test]
    fn a_converts_a_plain_frame_to_auto_layout() {
        let mut s = live();
        let node = s.editor.selection().key().expect("a selection");
        // Strip the layout first, so there is something to convert.
        s.editor
            .run(client::Command::Set {
                node,
                key: client::layout::CLASS.to_string(),
                value: "w-full h-10".to_string(),
            })
            .expect("set");
        assert!(!layout(&s).flex);

        assert_eq!(navigate(&mut s, &Key::Text("a".into())), Handled::Commit);
        assert!(layout(&s).flex, "A must convert it");
    }

    #[test]
    fn a_on_a_frame_that_is_already_auto_layout_passes_through() {
        // Rather than pushing a no-op onto the undo stack.
        let mut s = live();
        assert!(layout(&s).flex, "the seed is auto layout");
        assert_eq!(navigate(&mut s, &Key::Text("a".into())), Handled::No);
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
    /// The edited scene must actually **reflow**, not merely differ.
    ///
    /// Two screenshots captioned before and after that show the same thing
    /// read as a pass. The first version of this asserted the class string
    /// changed, which it did — while the picture stayed identical, because the
    /// edit was padding on a frame with no children.
    #[test]
    fn the_edited_scene_moves_the_page() {
        let mut plain = State::default();
        super::scene_live(&mut plain);
        let mut edited = State::default();
        super::scene_edited(&mut edited);

        let rects = |s: &State| {
            let theme = crate::document::theme();
            let page = s.editor.children(client::ROOT)[0];
            client::layout::solve(
                &s.editor,
                page,
                client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
                &theme,
            )
        };

        let before = rects(&plain);
        let after = rects(&edited);
        assert_eq!(before.len(), after.len(), "no layer may appear or vanish");
        let moved = before
            .iter()
            .zip(&after)
            .filter(|(a, b)| (a.y - b.y).abs() > 0.5)
            .count();
        assert!(
            moved >= 3,
            "the edit must move the page, not just its class: {moved} of {} layers moved",
            before.len()
        );
        assert!(edited.editor.history().can_undo(), "and it is undoable");
    }
}
