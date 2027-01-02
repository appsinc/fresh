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

    // **A number mid-entry owns the keyboard.** Typing into the focused
    // field is a mode: digits begin it, every expression character extends
    // it, Enter evaluates and writes, Escape abandons. While it is open no
    // bare letter below may fire, or `4*2` would arm the text tool twice.
    if let Some(handled) = field_entry_key(s, key) {
        return Some(handled);
    }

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
            // A value mid-entry commits before the focus moves, the way
            // every inspector a designer knows treats Tab.
            commit_field_entry(s);
            s.field = (s.field + 1) % focus_len(s);
            Some(Handled::Commit)
        }
        // Previous and next value for the focused field. On a number that is a
        // step; on an enumeration it is the next member. Both are "the control
        // moved one notch", which is what the key means.
        // Swap the instance to the document's other component. Two components
        // in the seed, so this is a toggle; picking from a list is D-26's.
        //
        // **Still a bare letter**, because `s` is not a tool's. Only `v`, `h`,
        // `f` and `t` were taken back, and only those four.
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
        // The **document's** mode, not the editor's theme. `t` used to flip
        // the chrome and is the text tool now; `m` flips the artwork. They
        // look like the same control and are the one pair that must never be
        // wired together (`0013-design-conventions.md`).
        Key::Text(c) if c.eq_ignore_ascii_case("m") => {
            s.mode_dark = !s.mode_dark;
            Some(Handled::Commit)
        }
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
        _ => None,
    }
}

/// The focused field's number entry, when the key belongs to it.
///
/// Returns `None` for any key the entry does not claim, so everything else
/// falls through to the bindings below exactly as before.
fn field_entry_key(s: &mut State, key: &Key) -> Option<Handled> {
    let numeric_focused = matches!(
        focused(s),
        Some(Focus::Layout(field)) if field.numeric()
    );
    let open = s.field_entry.is_some();

    match key {
        Key::Text(c) if c.len() == 1 => {
            let ch = c.chars().next()?;
            let starts = ch.is_ascii_digit() || ch == '.';
            let extends = starts || matches!(ch, '+' | '-' | '*' | '/' | '(' | ')');
            // Digits begin an entry on a numeric field; operators only
            // extend one already open, so bare `-` stays the zoom key and
            // `/` stays free.
            if numeric_focused && (open && extends || !open && starts) {
                s.field_entry.get_or_insert_with(String::new).push(ch);
                s.edits += 1;
                return Some(Handled::Commit);
            }
            None
        }
        Key::Backspace if open => {
            if let Some(entry) = s.field_entry.as_mut() {
                entry.pop();
                if entry.is_empty() {
                    s.field_entry = None;
                }
            }
            s.edits += 1;
            Some(Handled::Commit)
        }
        Key::Enter if open => {
            commit_field_entry(s);
            Some(Handled::Commit)
        }
        Key::Escape if open => {
            s.field_entry = None;
            s.edits += 1;
            Some(Handled::Commit)
        }
        _ => None,
    }
}

/// Evaluate and write whatever is mid-entry; a non-expression writes
/// nothing and the entry is simply dropped, the way an unparseable paste is.
fn commit_field_entry(s: &mut State) {
    let Some(entry) = s.field_entry.take() else {
        return;
    };
    let Some(value) = crate::inspector::eval(&entry) else {
        s.edits += 1;
        return;
    };
    let Some(Focus::Layout(field)) = focused(s) else {
        return;
    };
    // One pipe for an exact value: the same seam a scrub streams through,
    // so a typed 45 and a scrubbed 45 cannot land differently.
    s.set_field_to(field, value);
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
    uploads: Option<&'a str>,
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
        // **The trouble line wins**, then the uploads still owed, then the
        // last export, then the save age. A landing that failed leaves the
        // person on a local document with no account behind it, and a strip
        // that said only "Saved" would be a screen quietly pretending
        // everything worked. The uploads line (0045) is the same honesty
        // about bytes: an image placed offline is cached and visible, and
        // its pixels are not on the server yet, so "Saved" alone would
        // overstate what a colleague can see.
        saved: s
            .trouble
            .as_deref()
            .or(uploads)
            .or(s.export_status.as_deref())
            .unwrap_or_else(|| saved_label(s)),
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
    let selected = s
        .active_page()
        .and_then(|page| crate::document_scene::selected_size(&s.doc.editor, page, s.active()));
    let size = selected.map_or_else(
        || "No selection".to_owned(),
        |(w, h)| format!("{} \u{00D7} {}", w.round() as i64, h.round() as i64),
    );
    let breakpoint = selected.map_or(2, |(w, _)| crate::document_scene::breakpoint_of(w));
    // What the store still owes the server (0045). Read fresh each build:
    // the drain runs in the frame loop and the strip must not lag it.
    let owed = s.assets.owed();
    let uploads = match owed {
        0 => None,
        1 => Some("1 upload pending".to_owned()),
        n => Some(format!("{n} uploads pending")),
    };
    col()
        // Keyed as a canvas root so `canvas_host` can find its presented width
        // and derive the point-to-pixel scale. Get this wrong and the canvas
        // draws into a fraction of its slot, which reads as a layout bug.
        .key(crate::canvas_host::LIVE_ROOT_KEY)
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .children(crate::picker::view(s, p).into_iter().collect::<Vec<_>>())
        .child(screens::editor::live(screens::editor::Live {
            p,
            editor: &s.doc.editor,
            field: s.field,
            // The selection's own viewport, not the base: the inspector
            // describes what the canvas paints, and the canvas paints each
            // frame at its own breakpoint (D-35).
            active: s.selection_active(),
            file: s.file.as_ref().map_or("Untitled", |f| f.name.as_str()),
            status: &status(s, p, &size, breakpoint, uploads.as_deref()),
            dock: (s.creative.mode != crate::creative_state::EditorMode::Motion)
                .then(|| crate::tools::dock(s.tool, s.shape, p)),
            rail: s.rail_open,
            zoom: s.view.zoom,
            rows: s.visible_rows(),
            collapsed: &s.collapsed,
            folded: &s.folded,
            renaming: s.renaming.map(|node| (node, &s.rename_field)),
            pages: s.page_rows(),
            rail_tab: s.rail_tab,
            components: s.component_cards(),
            search: &s.component_filter,
            document_theme: crate::document::theme(&s.doc.editor),
            theme_body: if s.rail_tab == crate::RailTab::Theme {
                screens::theme_panel::body(s, p)
            } else {
                Vec::new()
            },
            search_body: if s.rail_tab == crate::RailTab::Design && s.searching() {
                screens::search_panel::body(s, p)
            } else {
                Vec::new()
            },
            find: s.find_open.then(|| s.find_field.clone()),
            states: crate::breakpoint::state_switcher(s, p),
            jsx: if s.inspector_code {
                crate::screens::jsx_panel::code_mode(s, p)
            } else {
                Vec::new()
            },
            inspector_code: s.inspector_code,
            proto_panel: if s.inspector_proto {
                s.doc
                    .editor
                    .selection()
                    .key()
                    .map(|node| crate::screens::proto_panel::view_live(s, node, p))
            } else {
                None
            },
            field_entry: s.field_entry.clone(),
            padding_unlinked: s.padding_unlinked,
            corners_unlinked: s.corners_unlinked,
            colour_row: s.colour_row,
            stroke_unlinked: s.stroke_unlinked,
            effect_open: s.effect_open,
            gradient_open: s.gradient_open,
            image_open: s.image_open,
            grid_open: s.grid_open,
            alt: Some(&s.alt_field),
            comments_panel: s
                .comments_open
                .then(|| crate::screens::comments::sidebar(s, p)),
            presence: crate::presence::top_bar(s, p),
            typography: screens::typography_panel::section(s, p),
            export_scale: s.export_scale,
            mode_bar: screens::mode_bar::mode_bar(s.creative.mode, p),
            creative_panel: match s.creative.mode {
                crate::creative_state::EditorMode::Design => None,
                crate::creative_state::EditorMode::Vector => {
                    Some(screens::vector_panel::view(s, p))
                }
                crate::creative_state::EditorMode::Photo => Some(screens::photo_panel::view(s, p)),
                crate::creative_state::EditorMode::Shaders => {
                    Some(screens::shader_panel::view(s, p))
                }
                crate::creative_state::EditorMode::Motion => {
                    Some(screens::motion_panel::view(s, p))
                }
                crate::creative_state::EditorMode::Code => Some(screens::code_panel::view(s, p)),
            },
        }))
        .children(
            (s.creative.mode == crate::creative_state::EditorMode::Motion)
                .then(|| screens::motion_timeline::dock(s, p))
                .into_iter()
                .collect::<Vec<_>>(),
        )
        // D-54, after the editor: a pinned overlay is positioned, not
        // lifted — z-order is sibling order, and the first cut of this sat
        // behind the editor and never showed.
        .children(crate::screens::palette::overlay(s, p))
        .children(crate::screens::insert::overlay(s, p))
        .children(crate::screens::export_dialog::overlay(s, p))
        .children(crate::screens::import_dialog::overlay(s, p))
        .children(crate::screens::import_dialog::report_overlay(s, p))
        .children(crate::screens::share_modal::overlay(s, p))
        .children(crate::screens::comments::pins(s, p))
        .children(crate::screens::comments::thread_popover(s, p))
        .children(crate::convert::strip(s, p).into_iter().collect::<Vec<_>>())
        .children(crate::screens::toasts::overlay(s, p))
        .children(crate::text_editing::overlay(s, p))
        .children(crate::text_editing::toolbar(s, p))
        .children(crate::presence::cursors(s, p))
        .children(crate::presence::follow_border(s))
        .children(crate::presence::follow_pill(s, p))
        .children(
            s.proto_session
                .as_ref()
                .map(|session| {
                    crate::presentation::overlay_live(s, session, p).pin(
                        Some(0.0),
                        Some(0.0),
                        Some(0.0),
                        Some(0.0),
                    )
                })
                .into_iter()
                .collect::<Vec<_>>(),
        )
        .children(
            crate::onboarding::overlay_live(s, p)
                .map(|overlay| overlay.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
                .into_iter()
                .collect::<Vec<_>>(),
        )
        // **Over the editor, the way it goes over the dashboard.** `⌘/` is
        // meant to answer "what was that key" at any moment; a reference that
        // only one of the product's two surfaces can show is one half of the
        // app's keyboard left undocumented.
        .children(
            crate::settings::shortcuts::view(s, p)
                .map(|overlay| overlay.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
                .into_iter()
                .collect::<Vec<_>>(),
        )
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod live_tests;

#[cfg(test)]
#[cfg(test)]
#[path = "paint_field_tests.rs"]
mod paint_field_tests;

#[cfg(test)]
#[path = "text_editing_tests.rs"]
mod text_editing_tests;

#[path = "field_tests.rs"]
mod field_tests;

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
        let mut s = State {
            doc: client::Live::new(
                client::Editor::new(1),
                crate::host::socket::doc_offline(),
                "offline",
            ),
            ..State::default()
        };
        // **With a page in it**, because every real file has one the moment it
        // is opened (D-100). A fixture shaped unlike a real document is how
        // six defects reached a person's hands through a green suite.
        s.migrate_pages();
        s
    }
}

#[cfg(test)]
#[path = "canvas_tests.rs"]
mod canvas_tests;

#[cfg(test)]
#[path = "grid_tests.rs"]
mod grid_tests;

#[cfg(test)]
#[path = "chrome_tests.rs"]
mod chrome_tests;

#[cfg(test)]
#[path = "drag_tests.rs"]
mod drag_tests;

#[cfg(test)]
#[path = "paint_tests.rs"]
mod paint_tests;

#[cfg(test)]
#[path = "palette_tests.rs"]
mod palette_tests;

#[cfg(test)]
#[path = "toast_tests.rs"]
mod toast_tests;

#[cfg(test)]
#[path = "presence_tests.rs"]
mod presence_tests;

#[cfg(test)]
#[path = "share_tests.rs"]
mod share_tests;

#[cfg(test)]
#[path = "picker_tests.rs"]
mod picker_tests;

#[cfg(test)]
#[path = "page_tests.rs"]
mod page_tests;

#[cfg(test)]
#[path = "align_tests.rs"]
mod align_tests;

#[cfg(test)]
#[path = "component_tests.rs"]
mod component_tests;

#[cfg(test)]
#[path = "theme_panel_tests.rs"]
mod theme_panel_tests;

#[cfg(test)]
#[path = "search_tests.rs"]
mod search_tests;

#[cfg(test)]
#[path = "typography_tests.rs"]
mod typography_tests;

#[cfg(test)]
#[path = "instance_tests.rs"]
mod instance_tests;

#[cfg(test)]
#[path = "export_tests.rs"]
mod export_tests;

#[cfg(test)]
#[path = "layer_tests.rs"]
mod layer_tests;
