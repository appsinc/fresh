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

use crate::inspector::{Focus, cycle_value, focus_len, focused};
use crate::{CAPTION_H, Handled, State, screens};

/// The editing loop, as keys.
///
/// `None` means "not a live-mode key" and lets the gallery handle it, so `t`
/// still flips the theme and `e` still leaves.
///
/// Every one of these goes through a [`client::Command`] or through undo. There
/// is no path from a keypress to the document that skips the command set — the
/// `Editor` does not expose one.
pub(crate) fn live_key(s: &mut State, key: &Key) -> Option<Handled> {
    use client::tree;

    let rows = tree::rows(&s.doc.editor);
    match key {
        Key::Down | Key::Up => {
            let delta = if matches!(key, Key::Down) { 1 } else { -1 };
            let from = s.doc.editor.selection().key();
            let next = tree::step(&rows, from, delta)?;
            s.doc.editor.selection_mut().select(next);
            Some(Handled::Commit)
        }
        // Move the focus down the inspector. A real field takes text and a
        // caret, which needs focus handling the gallery does not have; cycling
        // the focused row is the smallest thing that is still *the* inspector
        // driving the document rather than a demo beside it.
        Key::Tab => {
            s.field = (s.field + 1) % focus_len(s);
            Some(Handled::Commit)
        }
        // Previous and next value for the focused field. On a number that is a
        // step; on an enumeration it is the next member. Both are "the control
        // moved one notch", which is what the key means.
        Key::Text(c) if c == "[" || c == "]" => {
            let node = s.doc.editor.selection().key()?;
            let theme = crate::document::theme(&s.doc.editor);
            let forward = c == "]";
            let command = match focused(s)? {
                // A variant is a closed set, so stepping cycles it — the same
                // reading of `[` and `]` the enumerated layout fields have.
                Focus::Variant(axis) => {
                    let library = client::component::library(&s.doc.editor);
                    let tree = client::component::component_of(&s.doc.editor, node, &library)?;
                    let found = client::component::axes(&s.doc.editor, node, tree)
                        .into_iter()
                        .find(|a| a.name == axis)?;
                    let next = cycle_value(&found.values, &found.selected, forward);
                    client::component::set_variant(&s.doc.editor, node, &library, &axis, &next)?
                }
                Focus::Layout(field) => {
                    let change = field.step(&s.doc.editor, node, forward, &theme)?;
                    client::layout::change(&s.doc.editor, node, change, &theme)
                }
            };
            let applied = s.doc.run(command).ok()?;
            s.agent.record(&applied.ops);
            s.edits += 1;
            Some(Handled::Commit)
        }
        // Swap the instance to the document's other component. Two components
        // in the seed, so this is a toggle; picking from a list is D-26's.
        Key::Text(c) if c.eq_ignore_ascii_case("s") => {
            let node = s.doc.editor.selection().key()?;
            let library = client::component::library(&s.doc.editor);
            let current = client::component::component_of(&s.doc.editor, node, &library)?;
            let other = crate::document::COMPONENTS
                .iter()
                .map(|(name, _)| *name)
                .find(|name| *name != current.name)?;
            let command = client::component::swap(&s.doc.editor, node, other)?;
            let applied = s.doc.run(command).ok()?;
            s.agent.record(&applied.ops);
            s.edits += 1;
            Some(Handled::Commit)
        }
        // The **document's** mode, not the editor's theme. `t` flips the
        // chrome and stays the gallery's; `m` flips the artwork. They look
        // like the same control and are the one pair that must never be
        // wired together (`0013-design-conventions.md`).
        Key::Text(c) if c.eq_ignore_ascii_case("m") => {
            s.mode_dark = !s.mode_dark;
            Some(Handled::Commit)
        }
        // Cycle the focused colour variable's value, so a variable edit is
        // reachable from the keyboard like a layout one. `v` for variable.
        Key::Text(c) if c.eq_ignore_ascii_case("v") => {
            let theme = crate::document::theme(&s.doc.editor);
            let (ns, token, _) = crate::document::brand_token(&theme, s.active())?;
            let next = crate::document::next_brand(&theme, s.active());
            let command = client::theme::set(&s.doc.editor, ns, &token, &next)?;
            let applied = s.doc.run(command).ok()?;
            s.agent.record(&applied.ops);
            s.edits += 1;
            Some(Handled::Commit)
        }
        // Convert to auto layout — `0010-roadmap.md` calls it the most-used
        // command in Figma's equivalent. Silent when the frame already is one,
        // so it cannot push a no-op onto the undo stack.
        Key::Text(c) if c.eq_ignore_ascii_case("a") => {
            let node = s.doc.editor.selection().key()?;
            let command = client::layout::to_auto_layout(
                &s.doc.editor,
                node,
                &crate::document::theme(&s.doc.editor),
            )?;
            let applied = s.doc.run(command).ok()?;
            s.agent.record(&applied.ops);
            s.edits += 1;
            Some(Handled::Commit)
        }
        // `z` and `y` rather than `z` and shift-`z`: `navigate` takes a key
        // and not a `KeyEvent`, deliberately — `Tx` needs a live runtime, so
        // the tested seam is the key alone. Threading modifiers through it to
        // save one letter would cost the tests.
        Key::Text(c) if c.eq_ignore_ascii_case("z") => {
            // Undo is ops too — a tombstone cannot be lifted (D-035), so undo
            // re-creates. An agent that did not see them would read a document
            // the designer has already moved past.
            let applied = s.doc.undo()?;
            s.agent.record(&applied.ops);
            s.edits += 1;
            Some(Handled::Commit)
        }
        Key::Text(c) if c.eq_ignore_ascii_case("y") => {
            let applied = s.doc.redo()?;
            s.agent.record(&applied.ops);
            s.edits += 1;
            Some(Handled::Commit)
        }
        _ => None,
    }
}

/// The live editor, under the same caption strip as the gallery.
///
/// Built here rather than in `screens` because it is a function of `State` and
/// every entry in that table is `fn(Palette) -> El`. Keeping the signature is
/// what lets the other 64 stay static renders.
pub(crate) fn live_view(s: &State, p: Palette, dark: bool) -> El {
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
                    text(match s.file.as_ref() {
                        Some(file) => format!("{} · {}", file.name, s.doc.status_label()),
                        None => "D-16 from a real document".to_owned(),
                    })
                    .font(label_style())
                    .color(c(p.text)),
                )
                .child(row().key("sp").grow(1.0))
                .child(
                    text("↑/↓ layer · ⇥ field · [ ] value · S swap · M mode · V brand · Z undo · E exit")
                        .font(label_style())
                        .color(c(p.text_faint)),
                )
                .child(
                    text(s.theme.caption(dark))
                        .font(body_style())
                        .color(c(p.text_faint)),
                ),
        )
        .child(
            row()
                .key("stage")
                .w_full()
                .grow(1.0)
                .child(screens::editor::live(
                    p,
                    &s.doc.editor,
                    s.field,
                    s.active(),
                    s.file.as_ref().map_or("Untitled", |f| f.name.as_str()),
                )),
        )
}

#[cfg(test)]
mod live_tests {
    use super::State;
    use crate::inspector::{Field, Focus, focus_rows};
    use crate::{Handled, navigate};
    use client::tree;
    use rune::Key;

    /// The selected node's layout, as the inspector reads it.
    fn layout(s: &State) -> doc::Layout {
        let node = s.doc.editor.selection().key().expect("a selection");
        let theme = crate::document::theme(&s.doc.editor);
        let parent = client::layout::parent_axis(&s.doc.editor, node, &theme);
        client::layout::layout_of_with(
            &s.doc.editor,
            node,
            parent,
            s.active(),
            &client::component::library(&s.doc.editor),
            &theme,
        )
    }

    /// Move the inspector's focus to `field`.
    fn focus(s: &mut State, field: Field) {
        focus_on(s, &Focus::Layout(field));
    }

    /// Tab until the focus is on `want`.
    ///
    /// Searches the **unified** list rather than `Field::ALL`. It used to index
    /// the latter, which silently stopped meaning the same thing the moment
    /// variant rows joined the order — `focus(Gap)` landed on a variant and
    /// the tests kept passing while asserting nothing they claimed.
    fn focus_on(s: &mut State, want: &Focus) {
        let rows = focus_rows(&s.doc.editor);
        let at = rows
            .iter()
            .position(|f| f == want)
            .unwrap_or_else(|| panic!("no row for {want:?} in {rows:?}"));
        for _ in 0..=rows.len() {
            if s.field == at {
                return;
            }
            navigate(s, &Key::Tab);
        }
        panic!("tab never reached {want:?}");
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
        let rows = tree::rows(&s.doc.editor);
        let selected = rows.iter().find(|r| r.selected).expect("a selection");
        assert_eq!(selected.label, "Button · Primary");
    }

    #[test]
    fn down_and_up_move_the_selection_through_the_tree() {
        let mut s = live();
        let before = s.doc.editor.selection().key().expect("a selection");

        assert_eq!(navigate(&mut s, &Key::Down), Handled::Commit);
        let after = s.doc.editor.selection().key().expect("still selected");
        assert_ne!(after, before, "down must move");

        assert_eq!(navigate(&mut s, &Key::Up), Handled::Commit);
        assert_eq!(
            s.doc.editor.selection().key(),
            Some(before),
            "up must return"
        );
    }

    #[test]
    fn selection_movement_clamps_rather_than_wrapping() {
        let mut s = live();
        // Walk to the bottom and keep pressing.
        for _ in 0..40 {
            navigate(&mut s, &Key::Down);
        }
        let bottom = s.doc.editor.selection().key().expect("a selection");
        navigate(&mut s, &Key::Down);
        assert_eq!(
            s.doc.editor.selection().key(),
            Some(bottom),
            "must not wrap"
        );
    }

    #[test]
    fn a_bracket_changes_the_focused_field_and_z_puts_it_back() {
        let mut s = live();
        focus(&mut s, Field::Gap);
        let before = layout(&s).gap;

        assert_eq!(navigate(&mut s, &Key::Text("]".into())), Handled::Commit);
        assert_ne!(layout(&s).gap, before, "the gap must change");
        assert!(s.doc.editor.history().can_undo(), "and it must be undoable");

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
        // A plain frame, not the instance the seed opens on: an instance
        // inherits its component's layout, so there would be nothing to
        // convert and the key would correctly pass through.
        let node = client::tree::rows(&s.doc.editor)
            .iter()
            .find(|row| row.kind == client::tree::Kind::Frame)
            .expect("a frame")
            .node;
        s.doc.editor.selection_mut().select(node);
        s.doc
            .editor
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
        // Rather than pushing a no-op onto the undo stack. The seed opens on
        // an instance, whose flex comes from its component — which is exactly
        // the case that would have been missed if `to_auto_layout` read the
        // instance's own class alone.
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
        assert_eq!(
            s.doc.editor.history().undo_depth(),
            1,
            "five keys, one step"
        );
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
        let before = s.theme;
        assert_eq!(navigate(&mut s, &Key::Text("t".into())), Handled::Commit);
        assert_ne!(s.theme, before);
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
        assert!(!s.doc.editor.history().can_undo());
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
        crate::scenes::scene_live(&mut plain);
        let mut edited = State::default();
        crate::scenes::scene_edited(&mut edited);

        let rects = |s: &State| {
            let theme = crate::document::theme(&s.doc.editor);
            let page = crate::document::page(&s.doc.editor).expect("a page");
            client::layout::solve(
                &s.doc.editor,
                page,
                client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
                s.active(),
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
        assert!(edited.doc.editor.history().can_undo(), "and it is undoable");
    }
    #[test]
    fn m_flips_the_documents_mode_and_leaves_the_chrome_alone() {
        // The pair that must never be wired together: `t` is the editor's
        // theme, `m` is the artwork's mode.
        let mut s = live();
        let chrome = s.theme;
        assert!(!s.mode_dark);

        assert_eq!(navigate(&mut s, &Key::Text("m".into())), Handled::Commit);
        assert!(s.mode_dark, "the document's mode flipped");
        assert_eq!(s.theme, chrome, "the editor's theme did not");

        assert_eq!(navigate(&mut s, &Key::Text("t".into())), Handled::Commit);
        assert_ne!(s.theme, chrome, "the chrome flipped");
        assert!(s.mode_dark, "and the document's mode did not");
    }

    #[test]
    fn the_mode_repaints_without_touching_the_document() {
        let mut s = live();
        let page = crate::document::page(&s.doc.editor).expect("a page");
        let before = s
            .doc
            .editor
            .document()
            .get(page, client::layout::CLASS)
            .map(str::to_string);
        let theme = crate::document::theme(&s.doc.editor);
        let library = client::component::library(&s.doc.editor);
        let light = client::paint::fill_with(&s.doc.editor, page, s.active(), &library, &theme);

        navigate(&mut s, &Key::Text("m".into()));
        let dark = client::paint::fill_with(&s.doc.editor, page, s.active(), &library, &theme);

        assert_ne!(light, dark, "the canvas must repaint");
        assert_eq!(
            s.doc
                .editor
                .document()
                .get(page, client::layout::CLASS)
                .map(str::to_string),
            before,
            "and no class string may change"
        );
        assert!(
            !s.doc.editor.history().can_undo(),
            "a mode switch is a view change, not an edit"
        );
    }

    #[test]
    fn v_edits_a_variable_and_z_puts_it_back() {
        let mut s = live();
        let theme = crate::document::theme(&s.doc.editor);
        let before = crate::document::brand_token(&theme, s.active()).expect("a brand");

        assert_eq!(navigate(&mut s, &Key::Text("v".into())), Handled::Commit);
        let after =
            crate::document::brand_token(&crate::document::theme(&s.doc.editor), s.active())
                .expect("a brand");
        assert_ne!(after.2, before.2, "the variable changed");
        assert!(s.doc.editor.history().can_undo(), "and it is an edit");

        navigate(&mut s, &Key::Text("z".into()));
        let undone =
            crate::document::brand_token(&crate::document::theme(&s.doc.editor), s.active())
                .expect("a brand");
        assert_eq!(undone.2, before.2);
    }

    #[test]
    fn a_variable_edit_repaints_every_node_that_uses_it() {
        // What a variable is for. The seed's button and nothing else carries
        // `bg-brand`, so this also pins that the edit is not global.
        let mut s = live();
        let theme = crate::document::theme(&s.doc.editor);
        let fills = |s: &State, theme: &doc::theme::Theme| {
            client::tree::rows(&s.doc.editor)
                .iter()
                .map(|r| {
                    client::paint::fill_with(
                        &s.doc.editor,
                        r.node,
                        s.active(),
                        &client::component::library(&s.doc.editor),
                        theme,
                    )
                })
                .collect::<Vec<_>>()
        };
        let before = fills(&s, &theme);

        navigate(&mut s, &Key::Text("v".into()));
        let after = fills(&s, &crate::document::theme(&s.doc.editor));

        let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
        assert_eq!(changed, 1, "exactly the layers using the token moved");
    }

    #[test]
    fn the_mode_scene_differs_from_the_plain_one_in_paint_and_not_in_chrome() {
        let mut plain = State::default();
        crate::scenes::scene_live(&mut plain);
        let mut moded = State::default();
        crate::scenes::scene_mode(&mut moded);

        assert_eq!(plain.theme, moded.theme, "the chrome is identical");
        assert_ne!(plain.mode_dark, moded.mode_dark);
        let page = crate::document::page(&plain.doc.editor).expect("a page");
        let theme = crate::document::theme(&plain.doc.editor);
        assert_ne!(
            client::paint::fill(&plain.doc.editor, page, plain.active(), &theme),
            client::paint::fill(&moded.doc.editor, page, moded.active(), &theme),
        );
    }
    #[test]
    fn tab_walks_variants_then_layout_in_one_order() {
        // Two lists that agree by luck is how the drawn row and the edited row
        // drift. Both panels read `focus_rows`.
        let s = live();
        let rows = focus_rows(&s.doc.editor);
        assert_eq!(
            rows.iter().take(2).cloned().collect::<Vec<_>>(),
            vec![
                Focus::Variant("variant".to_string()),
                Focus::Variant("size".to_string())
            ],
            "the seed opens on an instance of Button"
        );
        assert!(matches!(rows[2], Focus::Layout(Field::Direction)));
        assert_eq!(rows.len(), 2 + Field::ALL.len());
    }

    #[test]
    fn a_frame_has_no_variant_rows() {
        let mut s = live();
        let frame = client::tree::rows(&s.doc.editor)
            .iter()
            .find(|row| row.kind == client::tree::Kind::Frame)
            .expect("a frame")
            .node;
        s.doc.editor.selection_mut().select(frame);
        assert_eq!(focus_rows(&s.doc.editor).len(), Field::ALL.len());
    }

    #[test]
    fn a_bracket_on_a_variant_row_changes_the_variant_and_z_puts_it_back() {
        let mut s = live();
        let node = s.doc.editor.selection().key().expect("a selection");
        focus_on(&mut s, &Focus::Variant("variant".to_string()));
        let before = selected_variant(&s, node, "variant");

        assert_eq!(navigate(&mut s, &Key::Text("]".into())), Handled::Commit);
        assert_ne!(selected_variant(&s, node, "variant"), before);

        navigate(&mut s, &Key::Text("z".into()));
        assert_eq!(selected_variant(&s, node, "variant"), before);
    }

    #[test]
    fn a_variant_change_repaints_the_canvas() {
        // The claim that matters: it reaches the pixels, not only the props.
        let mut s = live();
        let node = s.doc.editor.selection().key().expect("a selection");
        let fill = |s: &State| {
            client::paint::fill_with(
                &s.doc.editor,
                node,
                s.active(),
                &client::component::library(&s.doc.editor),
                &crate::document::theme(&s.doc.editor),
            )
        };
        focus_on(&mut s, &Focus::Variant("variant".to_string()));
        let before = fill(&s);
        navigate(&mut s, &Key::Text("]".into()));
        assert_ne!(fill(&s), before, "primary became ghost");
    }

    #[test]
    fn an_override_survives_a_variant_change_through_the_keyboard() {
        // End to end, through `navigate`, because the claim is about the
        // product and not about `crates/client`, whose own suite covers it.
        let mut s = live();
        let node = s.doc.editor.selection().key().expect("a selection");

        // Give the instance an override by nudging a layout field.
        focus(&mut s, Field::Padding);
        navigate(&mut s, &Key::Text("]".into()));
        let override_class = s
            .doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .expect("an override")
            .to_string();
        assert!(!override_class.is_empty());

        focus_on(&mut s, &Focus::Variant("variant".to_string()));
        navigate(&mut s, &Key::Text("]".into()));

        assert_eq!(
            s.doc.editor.document().get(node, client::layout::CLASS),
            Some(override_class.as_str()),
            "the variant change must not touch the override"
        );
    }

    #[test]
    fn s_swaps_the_component_and_keeps_the_override() {
        let mut s = live();
        let node = s.doc.editor.selection().key().expect("a selection");
        focus(&mut s, Field::Padding);
        navigate(&mut s, &Key::Text("]".into()));
        let kept = s
            .doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .expect("an override")
            .to_string();

        assert_eq!(navigate(&mut s, &Key::Text("s".into())), Handled::Commit);
        assert_eq!(
            s.doc.editor.document().get(node, client::tree::TAG),
            Some("LineItem")
        );
        assert_eq!(
            s.doc.editor.document().get(node, client::layout::CLASS),
            Some(kept.as_str()),
            "a swap must not touch the override"
        );

        navigate(&mut s, &Key::Text("s".into()));
        assert_eq!(
            s.doc.editor.document().get(node, client::tree::TAG),
            Some("Button"),
            "and it swaps back"
        );
    }

    /// What an instance has selected on one axis, as the panel shows it.
    fn selected_variant(s: &State, node: crdt::NodeId, axis: &str) -> String {
        let library = client::component::library(&s.doc.editor);
        let tree =
            client::component::component_of(&s.doc.editor, node, &library).expect("a component");
        client::component::axes(&s.doc.editor, node, tree)
            .into_iter()
            .find(|a| a.name == axis)
            .expect("an axis")
            .selected
    }
    #[test]
    fn the_variant_scene_changes_the_variant_and_keeps_the_override() {
        // Three captures that differ only in ways nobody can name would read as
        // a pass. This pins what each one is for.
        let mut base = State::default();
        crate::scenes::scene_overridden(&mut base);
        let mut switched = State::default();
        crate::scenes::scene_variant(&mut switched);
        let mut swapped = State::default();
        crate::scenes::scene_swapped(&mut swapped);

        let node = base.doc.editor.selection().key().expect("a selection");
        let class = |s: &State| {
            s.doc
                .editor
                .document()
                .get(node, client::layout::CLASS)
                .unwrap_or_default()
                .to_string()
        };

        assert!(!class(&base).is_empty(), "the override exists");
        assert_eq!(class(&switched), class(&base), "and survives the variant");
        assert_eq!(class(&swapped), class(&base), "and survives the swap");

        assert_ne!(
            selected_variant(&switched, node, "variant"),
            selected_variant(&base, node, "variant"),
            "the variant actually changed"
        );
        assert_eq!(
            swapped.doc.editor.document().get(node, client::tree::TAG),
            Some("LineItem"),
            "and the swap actually swapped"
        );
    }
}
