//! D-57 / D-58 — the right-click menus: canvas and layer.
//!
//! Native `PopupMenu`s anchored at the pointer, not drawn cards: a context
//! menu is the one surface where matching the platform beats matching the
//! artboard, because dismissal, keyboard walking and screen-edge flipping
//! all come from the OS. The items are the artboard's; every id resolves to
//! a command that already exists, so this file routes and owns nothing.

use rune::{PointerEvent, PopupItem, PopupMenu, Tx};

use crate::State;

/// A right-click on the canvas: the layer menu over a node, the canvas menu
/// over nothing.
pub(crate) fn canvas_secondary(s: &mut State, e: &PointerEvent, tx: &mut Tx) {
    let at = e.window();
    match target_at(s, e.x, e.y) {
        Some(node) => {
            // The menu acts on what was under the pointer, so the selection
            // follows the click first — the way every canvas does it.
            s.doc.editor.selection_mut().select(node);
            s.field = 0;
            s.edits += 1;
            layer_menu(at, tx);
        }
        None => canvas_menu(at, tx),
    }
}

/// What a right-click at an element-local point lands on, if anything.
///
/// Split from the handler so the routing — the one decision this file makes —
/// is testable without a live `Tx`.
#[must_use]
pub(crate) fn target_at(s: &State, x: f32, y: f32) -> Option<crdt::NodeId> {
    let (cx, cy) = s.to_canvas(x, y);
    let page = s.active_page()?;
    crate::document_scene::hit(&s.doc.editor, page, s.active(), cx, cy)
}

/// A right-click on a layer row in the rail.
pub(crate) fn layer_secondary(s: &mut State, node: crdt::NodeId, e: &PointerEvent, tx: &mut Tx) {
    s.doc.editor.selection_mut().select(node);
    s.field = 0;
    s.edits += 1;
    layer_menu(e.window(), tx);
}

/// D-58's menu, as the artboard groups it: edit verbs, the component
/// verbs, the copies, then lock and hide. What the artboard draws and the
/// product does not do yet: z-order, the copy-as formats beyond JSX: is
/// absent rather than dead (D-088). Add auto layout exists now (0047).
fn layer_menu(at: rune::PointerPress, tx: &mut Tx) {
    let chord = |text: &str| {
        text.parse::<rune::Shortcut>()
            .expect("a chord the table holds")
    };
    let mut menu = PopupMenu::new()
        .item(PopupItem::new("copy", "Copy").key_equivalent(chord("mod+c")))
        .item(PopupItem::new("paste", "Paste").key_equivalent(chord("mod+v")))
        .item(PopupItem::new("duplicate", "Duplicate").key_equivalent(chord("mod+d")))
        .item(PopupItem::new("delete", "Delete"))
        .separator()
        .item(PopupItem::new("auto-layout", "Add auto layout").key_equivalent(chord("shift+a")))
        .separator()
        .item(PopupItem::new("component", "Create component").key_equivalent(chord("mod+alt+k")))
        .item(PopupItem::new("detach", "Detach instance"))
        .item(PopupItem::new("reset", "Reset overrides"))
        .separator()
        .item(PopupItem::new("copy-jsx", "Copy as JSX"))
        .item(PopupItem::new("copy-class", "Copy class string"))
        .separator();
    // Select same, one entry per criterion (0046), from the same table the
    // handler resolves ids through. Flat rather than a submenu: the native
    // popup has no nesting, and five short verbs read faster than a hover.
    for (_, id, label) in client::select_same::Criterion::ALL {
        menu = menu.item(PopupItem::new(
            id,
            format!("Select {}", label.to_lowercase()),
        ));
    }
    let menu = menu
        .separator()
        .item(PopupItem::new("rename", "Rename").key_equivalent(chord("mod+r")))
        .item(PopupItem::new("lock", "Lock"))
        .item(PopupItem::new("hide", "Hide"));
    tx.popup_menu(menu, at, |st: &mut State, picked, tx| {
        match picked {
            Some("copy") => crate::input::run_edit(st, crate::keys::Edit::Copy),
            Some("paste") => {
                // Through the same request-and-flush the chord takes, so a
                // menu paste and a `⌘V` cannot mean different things.
                st.request_paste();
                st.flush_paste(tx);
            }
            Some("duplicate") => st.duplicate_selection(),
            Some("delete") => st.delete_selection(),
            Some("auto-layout") => crate::input::run_edit(st, crate::keys::Edit::AutoLayout),
            Some("component") => crate::input::run_edit(st, crate::keys::Edit::MakeComponent),
            Some("detach") => st.detach_selection(),
            Some("reset") => st.reset_overrides(),
            Some("copy-jsx") => st.copy_jsx(tx),
            Some("copy-class") => st.copy_class_string(tx),
            Some(id) if client::select_same::Criterion::from_id(id).is_some() => {
                // Resolved through the same table the items were built from,
                // so a menu entry and its action cannot drift apart.
                if let Some(criterion) = client::select_same::Criterion::from_id(id) {
                    st.select_same(criterion);
                }
            }
            Some("rename") => {
                if let Some(node) = st.doc.editor.selection().key() {
                    st.begin_rename(node);
                }
            }
            Some("lock") => {
                if let Some(node) = st.doc.editor.selection().key() {
                    st.toggle_locked(node);
                }
            }
            Some("hide") => {
                if let Some(node) = st.doc.editor.selection().key() {
                    st.toggle_hidden(node);
                }
            }
            _ => return,
        }
        st.edits += 1;
    });
}

/// D-57's rows, minus the pixel grid: a menu row for a control that does not
/// exist yet would be the dead control this shell exists to stop shipping.
fn canvas_menu(at: rune::PointerPress, tx: &mut Tx) {
    let chord = |text: &str| {
        text.parse::<rune::Shortcut>()
            .expect("a chord the table holds")
    };
    let menu = PopupMenu::new()
        .item(PopupItem::new("paste", "Paste here").key_equivalent(chord("mod+v")))
        .separator()
        .item(PopupItem::new("frame", "Add frame").key_equivalent(chord("f")))
        .item(PopupItem::new("text", "Add text").key_equivalent(chord("t")))
        .separator()
        .item(PopupItem::new("fit", "Zoom to fit").key_equivalent(chord("shift+1")));
    tx.popup_menu(menu, at, |st: &mut State, picked, tx| {
        match picked {
            Some("paste") => {
                // Through the same request-and-flush the chord takes, so a
                // menu paste and a `⌘V` cannot mean different things.
                st.request_paste();
                st.flush_paste(tx);
            }
            Some("frame") => st.choose_tool(crate::tools::Tool::Frame),
            Some("text") => st.choose_tool(crate::tools::Tool::Text),
            Some("fit") => st.zoom_to_fit(),
            _ => return,
        }
        st.edits += 1;
    });
}

#[cfg(test)]
mod tests {
    /// Every chord the two menus print must parse, or the menu panics the
    /// first time somebody right-clicks. The strings live here because the
    /// builders take a live `Tx`.
    #[test]
    fn every_menu_chord_parses() {
        for chord in [
            "mod+c",
            "mod+v",
            "mod+d",
            "mod+alt+k",
            "mod+r",
            "f",
            "t",
            "shift+1",
            "shift+a",
        ] {
            assert!(
                chord.parse::<rune::Shortcut>().is_ok(),
                "{chord} does not parse",
            );
        }
    }
}
