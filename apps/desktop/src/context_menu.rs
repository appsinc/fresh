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

/// D-58's five rows, on the current selection.
fn layer_menu(at: rune::PointerPress, tx: &mut Tx) {
    let chord = |text: &str| {
        text.parse::<rune::Shortcut>()
            .expect("a chord the table holds")
    };
    let menu = PopupMenu::new()
        .item(PopupItem::new("copy-jsx", "Copy as JSX"))
        .item(PopupItem::new("duplicate", "Duplicate").key_equivalent(chord("mod+d")))
        .item(PopupItem::new("rename", "Rename").key_equivalent(chord("mod+r")))
        .separator()
        .item(PopupItem::new("lock", "Lock"))
        .item(PopupItem::new("delete", "Delete").destructive(true));
    tx.popup_menu(menu, at, |st: &mut State, picked, tx| {
        match picked {
            Some("copy-jsx") => {
                if let Some(node) = st.doc.editor.selection().key() {
                    tx.copy(client::component::jsx_of(&st.doc.editor, node));
                    st.copied = Some(("jsx".to_owned(), st.clock));
                }
            }
            Some("duplicate") => st.duplicate_selection(),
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
            Some("delete") => st.delete_selection(),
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
        .item(PopupItem::new("frame", "Add frame"))
        .item(PopupItem::new("text", "Add text"))
        .separator()
        .item(PopupItem::new("fit", "Zoom to fit"));
    tx.popup_menu(menu, at, |st: &mut State, picked, _| {
        match picked {
            Some("paste") => st.paste(),
            Some("frame") => st.choose_tool(crate::tools::Tool::Frame),
            Some("text") => st.choose_tool(crate::tools::Tool::Text),
            Some("fit") => st.zoom_to_fit(),
            _ => return,
        }
        st.edits += 1;
    });
}
