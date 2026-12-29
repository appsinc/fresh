//! The keyboard reference, as a dialog.
//!
//! # Why a dialog and not a settings page
//!
//! You read a shortcut list *while* trying to do the thing. A page you have
//! to navigate to — leaving the file you were working on — is a page you read
//! once, and the keys you were trying to learn are the ones you then cannot
//! practise. So it floats: `⌘/` from anywhere, Escape to dismiss, and the
//! work is still behind it.
//!
//! It is still listed in Settings, because that is where somebody looks for
//! "what are the shortcuts" the first time. The nav row is how they find out
//! the dialog exists; after that they use the key.
//!
//! # The list is the binding table, not a copy of it
//!
//! Every row comes from [`crate::keys::Action`] — the same table the handler
//! dispatches on. A shortcut cannot be documented here and missing from the
//! app, or bound in the app and absent here, because there is one table and
//! this renders it. `keys.rs` has the test that keeps it honest.

use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{label_style, title_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::State;
use crate::keys::Action;

/// How the actions are grouped for reading.
///
/// Grouped by what a person is doing rather than by which modifier they hold:
/// somebody looking for "how do I rename" scans *Files*, not *F-keys*.
const GROUPS: [(&str, &[Action]); 4] = [
    (
        "Files",
        &[
            Action::NewFile,
            Action::NewProject,
            Action::Open,
            Action::Rename,
            Action::Delete,
        ],
    ),
    ("Finding things", &[Action::Search, Action::Refresh]),
    (
        "View",
        &[Action::GridView, Action::ListView, Action::Settings],
    ),
    ("Everywhere", &[Action::Shortcuts]),
];

/// The dialog, or nothing when it is closed.
pub(crate) fn view(s: &State, p: Palette) -> Option<El> {
    if !s.shortcuts_open {
        return None;
    }

    // **Two columns, because one did not fit.** The editor's half doubled the
    // list, and a single column ran past the bottom of the window: what it
    // clipped was precisely the editor keys this sheet had just gained. A
    // reference is scanned rather than read, so the fix is to put it all on
    // screen at once rather than to make somebody scroll for the half they
    // came for.
    let mut dashboard = col().key("sc-left").grow(1.0).gap(space::S7);
    for (title, actions) in GROUPS {
        let mut group = col().key(title).w_full().gap(space::S1).child(
            text(title.to_owned())
                .font(label_style())
                .color(c(p.text_faint))
                .mb(space::S2),
        );
        for action in actions {
            group = group.child(line(*action, p));
        }
        dashboard = dashboard.child(group);
    }

    // Escape is the one key with no `Action`: it is handled directly in
    // `manage::keys` because what it closes depends on what is open, and a
    // table entry could not say that. It is still listed, because a person
    // looking for "how do I get out of this" looks here.
    dashboard = dashboard.child(pair("sc-close", "Close a dialog", "esc", p).mt(space::S6));

    // **The editor's own, from the table that binds them.** `keys::Edit`
    // carries both the chord and the label, so this list cannot drift from
    // what the keyboard actually does -- which is the whole reason the
    // dashboard's half is a table too.
    let mut editing = col().key("sc-right").grow(1.0).gap(space::S1).child(
        text("In the editor".to_owned())
            .font(label_style())
            .color(c(p.text_faint))
            .mb(space::S2),
    );
    for edit in crate::keys::Edit::ALL {
        editing = editing.child(pair(edit.label(), edit.label(), edit.chord(), p));
    }
    // The tools, which are bare letters rather than chords.
    let mut tools = col().key("sc-tools").w_full().gap(space::S1).child(
        text("Tools".to_owned())
            .font(label_style())
            .color(c(p.text_faint))
            .mb(space::S2)
            .mt(space::S6),
    );
    for tool in crate::tools::Tool::BAR.iter().flatten() {
        if let Some(key) = tool.shortcut() {
            tools = tools.child(pair(tool.label(), tool.label(), key, p));
        }
    }
    let body = row()
        .key("sc-body")
        .w_full()
        .gap(space::S8)
        .child(dashboard)
        .child(editing.child(tools));

    let panel = col()
        .key("shortcuts")
        .w(720.0)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .shadow(24.0, 64.0, c(p.shadow))
        .clip_rounded(radius::MODAL)
        .child(
            row()
                .key("sc-head")
                .w_full()
                .center_y()
                .gap(space::S5)
                .px(space::S7)
                .py(space::S5)
                .child(
                    text("Keyboard shortcuts".to_owned())
                        .font(title_style())
                        .color(c(p.text))
                        .grow(1.0),
                )
                .child(close(p)),
        )
        .child(el().key("sc-rule").w_full().h(1.0).fill(c(p.line)))
        .child(
            // **Capped, not grown.** `grow(1.0)` inside a panel that sizes
            // to its content resolves to nothing — the dialog came up as a
            // title bar with one word under it. A maximum height lets the
            // panel be as tall as the list until the list is too long, and
            // only then does it scroll.
            col()
                .key("sc-scroll")
                .w_full()
                .max_h(660.0)
                .px(space::S7)
                .py(space::S6)
                .scroll(rune::ScrollSpec::default())
                .child(body),
        );

    Some(
        col()
            .key("sc-scrim")
            .w_full()
            .h_full()
            .center()
            // Translucent, for the reason `home::modal` is: an opaque scrim
            // hides the thing you opened the reference in order to do.
            .fill(c(p.shadow))
            // Clicking outside closes it — the way people reach for first,
            // after the key they came here to learn.
            .on_press(|st: &mut State| st.shortcuts_open = false)
            .child(panel),
    )
}

/// One action: what it does, and the key that does it.
fn line(action: Action, p: Palette) -> El {
    pair(action.keycap(), action.label(), action.keycap(), p)
}

fn pair(key: &str, label: &str, keycap: &str, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .h(30.0)
        .center_y()
        .gap(space::S5)
        .child(
            text(label.to_owned())
                .font(ui_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(cap(keycap, p))
}

/// A keycap: the glyph in a bordered well, the way a menu prints one.
fn cap(keycap: &str, p: Palette) -> El {
    row()
        .key("cap")
        .center()
        .min_w(28.0)
        .h(22.0)
        .px(space::S3)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(
            text(keycap.to_owned())
                .font(label_style())
                .color(c(p.text_dim)),
        )
}

fn close(p: Palette) -> El {
    row()
        .key("sc-x")
        .role("button")
        .label("Close")
        .focusable(true)
        .center()
        .size(28.0, 28.0)
        .radius(radius::CONTROL)
        .fill(ui::clear())
        .child(rune::icon(&ui::icon::CLOSE, 14.0).color(c(p.text_dim)))
        .on_press(|st: &mut State| st.shortcuts_open = false)
}

#[cfg(test)]
mod tests {
    use super::GROUPS;
    use crate::keys::Action;

    /// **Every binding is documented, exactly once.** A shortcut the app
    /// honours and the dialog omits is one nobody discovers; a shortcut the
    /// dialog lists twice is a reader wondering which is right.
    #[test]
    fn the_dialog_lists_every_action_once() {
        let mut listed: Vec<Action> = GROUPS.iter().flat_map(|(_, a)| a.iter().copied()).collect();
        let before = listed.len();
        listed.sort_unstable_by_key(|a| format!("{a:?}"));
        listed.dedup();
        assert_eq!(before, listed.len(), "an action is listed twice");

        let mut all = Action::ALL.to_vec();
        all.sort_unstable_by_key(|a| format!("{a:?}"));
        assert_eq!(
            listed, all,
            "the dialog and the keyboard disagree about what exists",
        );
    }
}
