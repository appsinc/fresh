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
                    // **The trouble line wins.** A landing that failed leaves
                    // the person on a local document with no account behind
                    // it, and a caption that said only the file name would be
                    // a screen quietly pretending everything worked.
                    text(match (s.trouble.as_ref(), s.file.as_ref()) {
                        (Some(trouble), _) => trouble.clone(),
                        (None, Some(file)) => {
                            format!("{} · {}", file.name, s.doc.status_label())
                        }
                        (None, None) => "D-16 from a real document".to_owned(),
                    })
                    .font(label_style())
                    .color(c(if s.trouble.is_some() { p.reject } else { p.text })),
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
#[path = "live_tests.rs"]
mod live_tests;
