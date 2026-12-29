//! Live mode: D-16 driven by a real document.
//!
//! Split from `main.rs` when it crossed the 800-line cap, and the seam is a
//! real one — everything here is about the *editor*, and everything left there
//! is about the gallery that browses 64 static renders.
//!
//! Nothing in this file reaches the document directly. Every key goes through a
//! [`client::Command`] or through undo, because [`client::Editor`] exposes no
//! other way in.

use rune::{El, Key, col};
use ui::c;
use ui::tokens::Palette;

use crate::inspector::{Focus, cycle_value, focus_len, focused};
use crate::{Handled, State, screens};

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
        // Copy and paste. `c` and `v` without a modifier for the same reason
        // the rest are bare letters, and `v` is free here because the tool
        // shortcuts are D-60's.
        Key::Text(c) if c.eq_ignore_ascii_case("c") => {
            s.copy_selection();
            Some(Handled::Commit)
        }
        Key::Text(c) if c.eq_ignore_ascii_case("v") => {
            s.paste();
            Some(Handled::Commit)
        }
        // Group and ungroup. `g` and `u`, for the reason the other letters
        // here are letters: `navigate` takes a key and not a `KeyEvent`.
        Key::Text(c) if c.eq_ignore_ascii_case("g") => {
            s.group_selection();
            Some(Handled::Commit)
        }
        Key::Text(c) if c.eq_ignore_ascii_case("u") => {
            s.ungroup_selection();
            Some(Handled::Commit)
        }
        // Delete, which every tool binds to both of these.
        Key::Backspace | Key::Delete => {
            s.delete_selection();
            Some(Handled::Commit)
        }
        // Duplicate. `d` rather than a chord for the same reason `z` is undo
        // here: `navigate` takes a key and not a `KeyEvent`, deliberately, so
        // the tested seam is the key alone.
        Key::Text(c) if c.eq_ignore_ascii_case("d") => {
            s.duplicate_selection();
            Some(Handled::Commit)
        }
        // Rename, which opens the same prompt the dashboard renames with.
        Key::Text(c) if c.eq_ignore_ascii_case("r") => {
            let name = s
                .doc
                .editor
                .selection()
                .key()
                .and_then(|node| s.doc.editor.document().get(node, client::tree::NAME))
                .unwrap_or_default()
                .to_owned();
            s.ask(crate::manage::Prompt::RenameLayer(name));
            Some(Handled::Commit)
        }
        // Zoom, on the keys every editor uses. There is no wheel handler to
        // hang this on: Rune's scroll is a scroll container's, and the canvas
        // is one element owning a custom draw.
        Key::Text(c) if c == "+" || c == "=" => {
            let (w, h) = s.canvas_slot;
            s.zoom_at(1.0, w / 2.0, h / 2.0);
            Some(Handled::Commit)
        }
        Key::Text(c) if c == "-" || c == "_" => {
            let (w, h) = s.canvas_slot;
            s.zoom_at(-1.0, w / 2.0, h / 2.0);
            Some(Handled::Commit)
        }
        // `0` is 100% and `1` fits the page, which is what every editor binds.
        Key::Text(c) if c == "0" => {
            s.zoom_reset();
            Some(Handled::Commit)
        }
        Key::Text(c) if c == "1" => {
            s.zoom_to_fit();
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
/// What the status bar reports in live mode.
///
/// Every field is read from the document or the session. Nothing here is a
/// literal from the artboard: the strip is the one place a person looks to
/// find out whether their work is safe, and a hardcoded "Synced" would be a
/// lie told in the calmest possible voice.
fn status<'a>(
    s: &'a State,
    p: Palette,
    size: &'a str,
    breakpoint: usize,
) -> ui::chrome::Status<'a> {
    let (tone, sync) = match s.doc.status_label() {
        "synced" => (p.accept, "Synced"),
        "syncing" => (p.caution, "Saving"),
        "conflict" => (p.reject, "Conflict"),
        _ => (p.text_faint, "Offline"),
    };
    ui::chrome::Status {
        tone,
        sync,
        // **The trouble line wins.** A landing that failed leaves the person
        // on a local document with no account behind it, and a strip that said
        // only "Saved" would be a screen quietly pretending everything worked.
        saved: s.trouble.as_deref().unwrap_or_else(|| saved_label(s)),
        breakpoint,
        size,
        agent: s.mcp_http,
    }
}

/// How long ago the last edit was acknowledged, in words.
///
/// Words rather than a count, because the count would need a redraw every
/// second to stay true and the app deliberately sleeps when idle. "Saved
/// minutes ago" is honest at every moment it is on screen; "Saved 3 min ago"
/// is honest for sixty seconds and then quietly wrong.
fn saved_label(s: &State) -> &'static str {
    let Some(at) = s.saved_at else {
        // Nothing has been edited this session, so there is nothing to date.
        return "Up to date";
    };
    match (s.clock - at).max(0.0) as u64 {
        0..=4 => "Saved just now",
        5..=59 => "Saved seconds ago",
        60..=3599 => "Saved minutes ago",
        _ => "Saved earlier",
    }
}

/// Live mode: the editor shell, drawn from a real document.
///
/// **No caption strip.** What sat here was a debug line naming the screen and
/// its keys, above a window that already had a tab bar. D-16 has neither: the
/// tab bar names the file and the status bar reports its state, and both are
/// drawn below.
pub(crate) fn live_view(s: &State, p: Palette, _dark: bool) -> El {
    let selected = crate::document_scene::selected_size(&s.doc.editor, s.active());
    let size = selected.map_or_else(
        || "No selection".to_owned(),
        |(w, h)| format!("{} \u{00D7} {}", w.round() as i64, h.round() as i64),
    );
    let breakpoint = selected.map_or(2, |(w, _)| crate::document_scene::breakpoint_of(w));
    col()
        // Keyed as a canvas root so `canvas_host` can find its presented width
        // and derive the point-to-pixel scale. Get this wrong and the canvas
        // draws into a fraction of its slot, which reads as a layout bug.
        .key(crate::canvas_host::LIVE_ROOT_KEY)
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .child(screens::editor::live(screens::editor::Live {
            p,
            editor: &s.doc.editor,
            field: s.field,
            active: s.active(),
            file: s.file.as_ref().map_or("Untitled", |f| f.name.as_str()),
            status: &status(s, p, &size, breakpoint),
            dock: crate::tools::dock(s.tool, p),
            rail: s.rail_open,
            zoom: s.view.zoom,
            rows: s.visible_rows(),
            collapsed: &s.collapsed,
            folded: &s.folded,
        }))
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod live_tests;

/// Fixtures the test modules below share.
#[cfg(test)]
pub(crate) mod fixture {
    use crate::State;

    /// A state holding an empty document, which is what a new file is.
    ///
    /// **The state every real file opens in**, and the one nothing was tested
    /// against: every other fixture here starts from a seeded document that
    /// already has a page, which is how six defects reached a person's hands
    /// through a green suite.
    pub(crate) fn empty_file() -> State {
        State {
            doc: client::Live::new(
                client::Editor::new(1),
                sync::NativeSocket::offline(),
                "offline",
            ),
            ..State::default()
        }
    }
}

#[cfg(test)]
#[path = "canvas_tests.rs"]
mod canvas_tests;

#[cfg(test)]
#[path = "drag_tests.rs"]
mod drag_tests;

#[cfg(test)]
#[path = "layer_tests.rs"]
mod layer_tests;
