//! The edits every tool has: rename, delete, duplicate, group, copy, paste.
//!
//! Split from `canvas_tests.rs` at the 800-line cap. None of these is about
//! the canvas: they are what a layer tree offers whether or not anything is
//! drawn, which is the same seam `layers.rs` is split on.

use super::*;

/// Renaming a layer writes its name, and refuses an empty one.
#[test]
fn renaming_a_layer_writes_its_name() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");

    s.rename_selection("  Pay button  ");
    assert_eq!(
        s.doc.editor.document().get(node, client::tree::NAME),
        Some("Pay button"),
        "trimmed, so a stray space is not part of the name",
    );

    s.rename_selection("   ");
    assert_eq!(
        s.doc.editor.document().get(node, client::tree::NAME),
        Some("Pay button"),
        "an empty name would leave a row with nothing to click to fix it",
    );
}

/// Delete removes the selection, and never the page.
///
/// **The page is the ground everything sits on.** Deleting it leaves a file
/// with nothing to draw into and no way to make one, which is a door that
/// locks behind you.
#[test]
fn delete_removes_the_selection_but_never_the_page() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let before = client::tree::rows(&s.doc.editor).len();
    let page = crate::document::page(&s.doc.editor).expect("a page");

    let leaf = client::tree::rows(&s.doc.editor)
        .into_iter()
        .rev()
        .find(|r| !r.expandable)
        .expect("a leaf");
    s.doc.editor.selection_mut().select(leaf.node);
    s.delete_selection();
    assert_eq!(client::tree::rows(&s.doc.editor).len(), before - 1);
    assert!(
        s.doc.editor.selection().is_empty(),
        "and nothing is selected"
    );

    s.doc.editor.selection_mut().select(page);
    let standing = client::tree::rows(&s.doc.editor).len();
    s.delete_selection();
    assert_eq!(
        client::tree::rows(&s.doc.editor).len(),
        standing,
        "the page survives being asked to delete itself",
    );
}

/// Duplicate copies the whole subtree, not just its root.
///
/// **A shallow copy is not a duplicate.** Copying one node and leaving its
/// children produces an empty box where the person expected the thing they
/// were looking at.
#[test]
fn duplicate_copies_the_whole_subtree() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    let parent = client::tree::rows(&s.doc.editor)
        .into_iter()
        .find(|r| r.expandable && r.depth > 0)
        .expect("a layer with children");
    let kids = s.doc.editor.children(parent.node).len();
    let before = client::tree::rows(&s.doc.editor).len();

    s.doc.editor.selection_mut().select(parent.node);
    s.duplicate_selection();

    let after = client::tree::rows(&s.doc.editor).len();
    assert_eq!(
        after - before,
        kids + 1,
        "the copy brought its children: {kids} of them plus the root",
    );
    let copy = s
        .doc
        .editor
        .selection()
        .key()
        .expect("the copy is selected");
    assert_ne!(copy, parent.node, "and it is a new node, not the original");
    assert_eq!(
        s.doc.editor.children(copy).len(),
        kids,
        "with the same children",
    );
}

/// Grouping wraps siblings in a frame, where the first of them was.
///
/// **Where matters.** Appending the group at the end instead moves the whole
/// group to the bottom of its parent, which is a reorder nobody asked for.
#[test]
fn grouping_wraps_siblings_in_place() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    let parent = client::tree::rows(&s.doc.editor)
        .into_iter()
        .find(|r| r.expandable && r.depth > 0)
        .expect("a layer with children");
    let kids = s.doc.editor.children(parent.node);
    assert!(kids.len() >= 2, "the fixture has siblings to group");
    let (first, second) = (kids[0], kids[1]);
    let was_at = s
        .doc
        .editor
        .children(parent.node)
        .iter()
        .position(|n| *n == first)
        .expect("a position");

    s.doc.editor.selection_mut().set(vec![second, first]);
    s.group_selection();

    let group = s.doc.editor.selection().key().expect("the group");
    assert_eq!(
        s.doc.editor.children(group),
        vec![first, second],
        "both moved in, in document order rather than selection order",
    );
    assert_eq!(
        s.doc
            .editor
            .children(parent.node)
            .iter()
            .position(|n| *n == group),
        Some(was_at),
        "and the group sits where the first of them was",
    );
}

/// Ungrouping leaves the children where the group was.
#[test]
fn ungrouping_leaves_the_children_in_place() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    let parent = client::tree::rows(&s.doc.editor)
        .into_iter()
        .find(|r| r.expandable && r.depth > 0)
        .expect("a layer with children");
    let kids = s.doc.editor.children(parent.node);
    let (first, second) = (kids[0], kids[1]);
    let before = s.doc.editor.children(parent.node);

    s.doc.editor.selection_mut().set(vec![first, second]);
    s.group_selection();
    s.ungroup_selection();

    assert_eq!(
        s.doc.editor.children(parent.node),
        before,
        "group then ungroup is where you started",
    );
}

/// Grouping across two parents is refused.
///
/// **A group spanning parents would move nodes out of frames they were
/// deliberately put in**, which is a bigger edit than the one asked for.
#[test]
fn grouping_refuses_nodes_from_different_parents() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    let rows = client::tree::rows(&s.doc.editor);
    let deep = rows
        .iter()
        .find(|r| r.depth >= 2)
        .expect("a deep node")
        .node;
    let shallow = rows
        .iter()
        .find(|r| r.depth == 1)
        .expect("a shallow node")
        .node;
    let before = client::tree::rows(&s.doc.editor).len();

    s.doc.editor.selection_mut().set(vec![deep, shallow]);
    s.group_selection();

    assert_eq!(
        client::tree::rows(&s.doc.editor).len(),
        before,
        "no group was made",
    );
}

/// Copy and paste carry the subtree, not a reference to it.
///
/// **Values, not ids.** An id means nothing in another document, and the
/// clipboard has to survive closing the file it was filled from.
#[test]
fn paste_recreates_the_copied_subtree() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    let source = client::tree::rows(&s.doc.editor)
        .into_iter()
        .find(|r| r.expandable && r.depth > 0)
        .expect("a layer with children");
    let kids = s.doc.editor.children(source.node).len();
    let name = s
        .doc
        .editor
        .document()
        .get(source.node, client::tree::NAME)
        .unwrap_or_default()
        .to_owned();

    s.doc.editor.selection_mut().select(source.node);
    s.copy_selection();

    // Paste into a different frame, to prove it is a copy rather than a move.
    let elsewhere = client::tree::rows(&s.doc.editor)
        .into_iter()
        .find(|r| r.expandable && r.node != source.node && r.depth > 0)
        .expect("another frame");
    s.doc.editor.selection_mut().select(elsewhere.node);
    s.paste();

    let pasted = s.doc.editor.selection().key().expect("the pasted node");
    assert_ne!(pasted, source.node, "a new node, not the original");
    assert_eq!(
        s.doc.editor.children(pasted).len(),
        kids,
        "with the children it was copied with",
    );
    assert_eq!(
        s.doc.editor.document().get(pasted, client::tree::NAME),
        Some(name.as_str()),
        "and its properties",
    );
    assert!(
        s.doc.editor.children(elsewhere.node).contains(&pasted),
        "landing where it was pasted",
    );
    assert!(
        client::tree::rows(&s.doc.editor)
            .iter()
            .any(|r| r.node == source.node),
        "and the original is still there: this is a copy, not a move",
    );
}

/// Pasting twice makes two copies, so the clipboard is not consumed.
#[test]
fn the_clipboard_survives_being_pasted() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");
    s.copy_selection();

    let before = client::tree::rows(&s.doc.editor).len();
    s.doc.editor.selection_mut().select(node);
    s.paste();
    let once = client::tree::rows(&s.doc.editor).len();
    s.paste();
    let twice = client::tree::rows(&s.doc.editor).len();

    assert!(once > before, "the first paste landed");
    assert_eq!(
        twice - once,
        once - before,
        "and the second landed the same amount, so copying once is enough",
    );
}

/// Every chord the cheat sheet prints is a chord the editor answers.
///
/// **The reason both read one table.** A shortcut that disagrees with the
/// reference advertising it is worse than one nobody knows about, and the
/// dashboard's half already works this way.
#[test]
fn every_advertised_editor_chord_is_bound() {
    use crate::keys::Edit;
    use rune::{Key, KeyEvent, Mods};

    let press = |key: Key, mods: Mods| KeyEvent { key, mods };
    // **Rune delivers a chord as `Key::Command`, a distinct variant**, not as
    // text with a modifier held. Building it the other way is what this test
    // got wrong first, and it is also why `keys::tool` can never match a
    // chord: it requires `Key::Text`.
    let cmd = |c: char, shift: bool| {
        press(
            Key::Command(c),
            Mods {
                cmd: true,
                shift,
                ..Mods::default()
            },
        )
    };

    // Each chord the sheet prints, pressed, must resolve to the edit it names.
    let cases: Vec<(Edit, KeyEvent)> = vec![
        (Edit::Undo, cmd('z', false)),
        (Edit::Redo, cmd('z', true)),
        (Edit::Copy, cmd('c', false)),
        (Edit::Paste, cmd('v', false)),
        (Edit::Duplicate, cmd('d', false)),
        (Edit::Group, cmd('g', false)),
        (Edit::Ungroup, cmd('g', true)),
        (Edit::Rename, cmd('r', false)),
        (Edit::ZoomActual, cmd('0', false)),
        (Edit::ZoomOut, cmd('-', false)),
        (Edit::ToggleRail, cmd('\\', false)),
        (Edit::ToggleVisibility, cmd('h', true)),
        (Edit::Delete, press(Key::Backspace, Mods::default())),
    ];
    for (edit, event) in cases {
        assert_eq!(
            crate::keys::editing(&event),
            Some(edit),
            "{} is advertised as {}",
            edit.label(),
            edit.chord(),
        );
    }

    // And every entry in the table has a chord and a label, so none can be
    // listed blank.
    for edit in Edit::ALL {
        assert!(!edit.chord().is_empty(), "{edit:?} has a chord");
        assert!(!edit.label().is_empty(), "{edit:?} has a label");
    }
}

/// The tool letters pick tools, and a chord on the same letter does not.
///
/// **The one pair that would otherwise collide**: `V` is the select tool and
/// `⌘V` is paste, so the chord table has to be read first.
#[test]
fn a_bare_letter_picks_a_tool_and_a_chord_does_not() {
    use rune::{Key, KeyEvent, Mods};

    let bare = |c: char| KeyEvent {
        key: Key::Text(c.to_string()),
        mods: Mods::default(),
    };
    assert_eq!(
        crate::keys::tool(&bare('v')),
        Some(crate::tools::Tool::Select)
    );
    assert_eq!(
        crate::keys::tool(&bare('h')),
        Some(crate::tools::Tool::Hand)
    );
    assert_eq!(
        crate::keys::tool(&bare('f')),
        Some(crate::tools::Tool::Frame)
    );
    assert_eq!(
        crate::keys::tool(&bare('t')),
        Some(crate::tools::Tool::Text)
    );

    let with_cmd = KeyEvent {
        key: Key::Command('v'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    assert_eq!(
        crate::keys::tool(&with_cmd),
        None,
        "a chord is never a tool, or paste would pick the select tool",
    );
    assert_eq!(
        crate::keys::editing(&with_cmd),
        Some(crate::keys::Edit::Paste)
    );

    // Every tool the toolbar offers as available advertises a key.
    for tool in crate::tools::Tool::BAR.iter().flatten() {
        if tool.available() {
            assert!(
                tool.shortcut().is_some(),
                "{tool:?} is offered and has no key",
            );
        }
    }
}

/// Renaming happens where the name is, and Escape leaves it alone.
///
/// **In place, not in a dialog.** A rename that opened a dialog over the
/// canvas happened somewhere other than where the name is, which left the
/// person checking afterwards that it had landed on the right layer.
#[test]
fn a_layer_is_renamed_where_its_name_is_drawn() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");
    let before = s
        .doc
        .editor
        .document()
        .get(node, client::tree::NAME)
        .unwrap_or_default()
        .to_owned();

    s.begin_rename(node);
    assert_eq!(
        s.focus_field,
        Some("rename"),
        "the field asked for the keyboard through `Tx`, not through the flag",
    );
    assert_eq!(s.rename_field.text, before, "it opens on the current name");

    // Every text key belongs to the field while it is open.
    for ch in ["d", "t", "e", "f", "v"] {
        assert_eq!(
            crate::input::navigate(&mut s, &rune::Key::Text(ch.to_owned())),
            crate::Handled::No,
            "`{ch}` belongs to the field while a rename is open",
        );
    }

    s.rename_field.text = "Checkout CTA".to_owned();
    s.commit_rename();
    assert_eq!(
        s.doc.editor.document().get(node, client::tree::NAME),
        Some("Checkout CTA"),
    );
    assert_eq!(s.renaming, None, "and the edit is over");
    assert_eq!(s.focus_field, None, "with the focus request spent");

    // Escape puts nothing back, because nothing was written.
    s.begin_rename(node);
    s.rename_field.text = "Discarded".to_owned();
    s.cancel_rename();
    assert_eq!(
        s.doc.editor.document().get(node, client::tree::NAME),
        Some("Checkout CTA"),
        "Escape changed nothing",
    );
    assert_eq!(s.renaming, None);
}

/// An empty name is refused rather than written.
#[test]
fn a_rename_to_nothing_is_refused() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");
    let before = s
        .doc
        .editor
        .document()
        .get(node, client::tree::NAME)
        .unwrap_or_default()
        .to_owned();

    s.begin_rename(node);
    s.rename_field.text = "   ".to_owned();
    s.commit_rename();

    assert_eq!(
        s.doc.editor.document().get(node, client::tree::NAME),
        Some(before.as_str()),
        "a row with nothing in it is a row nobody can click to fix",
    );
}

/// Double-clicking a layer row starts the rename, which is where every tree
/// in every editor puts it.
#[test]
fn double_clicking_a_row_renames_it() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let rows = s.visible_rows();
    let third = rows.get(2).map(|row| row.node).expect("a third row");

    s.rename_visible(2);
    assert_eq!(s.renaming, Some(third), "the row under the pointer");
    assert_eq!(
        s.doc.editor.selection().key(),
        Some(third),
        "and it is selected, so the inspector follows",
    );
}

/// The clipboard crosses files, which is the whole reason it holds a subtree
/// rather than a node id.
///
/// **An id means nothing in another document.** Copying a reference and
/// pasting it into a file that has never seen that id is the version of this
/// that compiles, succeeds, and pastes nothing.
#[test]
fn a_copy_survives_closing_the_file_it_came_from() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");
    let name = s
        .doc
        .editor
        .document()
        .get(node, client::tree::NAME)
        .unwrap_or_default()
        .to_owned();
    let children = s.doc.editor.children(node).len();
    s.copy_selection();

    // The file is closed: a new, empty document, and the agent reset.
    s.close_file();
    assert!(
        client::tree::rows(&s.doc.editor).is_empty(),
        "the document really is a different one",
    );
    assert!(!s.clipboard.is_empty(), "but the clipboard came along");

    // A new file, with somewhere to paste into.
    s.insert_frame(400.0, 300.0);
    let page = s.doc.editor.selection().key().expect("the new frame");
    s.paste();

    let pasted = s
        .doc
        .editor
        .children(page)
        .into_iter()
        .next_back()
        .expect("something landed");
    assert_eq!(
        s.doc.editor.document().get(pasted, client::tree::NAME),
        Some(name.as_str()),
        "the layer arrived by value, with its name",
    );
    assert_eq!(
        s.doc.editor.children(pasted).len(),
        children,
        "and its whole subtree came with it",
    );
}

/// Duplicating a frame puts the copy beside it, not inside it.
///
/// **Driven on the shape a new file actually has**: one frame with a text
/// layer in it, which is what every file this product creates starts as. The
/// seeded fixture is three levels deep and hid this.
#[test]
fn duplicate_puts_the_copy_beside_the_original() {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    s.choose_tool(crate::tools::Tool::Text);
    s.insert_here();
    let text = s.doc.editor.selection().key().expect("the text layer");
    assert_eq!(s.doc.editor.children(frame), vec![text]);

    s.doc.editor.selection_mut().select(frame);
    s.duplicate_selection();

    let parent = s
        .doc
        .editor
        .document()
        .placement(frame)
        .map(|(p, _)| p)
        .expect("the frame has a parent");
    // The frame's parent is the page (D-100), whose children are all layers.
    let siblings = s.doc.editor.children(parent);
    assert_eq!(siblings.len(), 2, "two frames, side by side: {siblings:?}");
    assert_eq!(
        s.doc.editor.children(frame),
        vec![text],
        "and the original kept exactly its own child",
    );
    let copy = siblings
        .into_iter()
        .find(|node| *node != frame)
        .expect("the copy");
    assert_eq!(
        s.doc.editor.children(copy).len(),
        1,
        "the copy carries one text layer, not a nest of them",
    );
}

/// Duplicating a text layer puts the copy beside it, not inside it.
///
/// **Found in the built app, on a real file**: `Frame > Text` became
/// `Frame > Text > Text`, so the second copy was laid out inside the first
/// and a third would nest again. The frame case passed throughout, which is
/// why this one is its own test.
#[test]
fn duplicating_a_text_layer_does_not_nest_it() {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    s.choose_tool(crate::tools::Tool::Text);
    s.insert_here();
    let text = s.doc.editor.selection().key().expect("the text layer");

    s.duplicate_selection();

    assert_eq!(
        s.doc.editor.children(text),
        Vec::<crdt::NodeId>::new(),
        "the copy did not land inside the original",
    );
    assert_eq!(
        s.doc.editor.children(frame).len(),
        2,
        "it landed beside it, in the frame they share",
    );
}

/// Hiding a layer takes it off the canvas and out of the hit test, and the
/// rail still lists it — or there would be no way back.
#[test]
fn a_hidden_layer_leaves_the_canvas_but_not_the_rail() {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    let child = {
        let applied = s
            .doc
            .run(client::Command::Insert {
                parent: frame,
                place: client::Place::Last,
                props: vec![
                    (client::tree::NAME.to_string(), "Banner".to_owned()),
                    (client::tree::TAG.to_string(), "div".to_owned()),
                    (
                        client::layout::CLASS.to_string(),
                        "w-[100px] h-[50px] bg-ink".to_owned(),
                    ),
                ],
            })
            .expect("a child");
        applied
            .ops
            .iter()
            .find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("an id")
    };
    let page = s.active_page().expect("a page");
    let on_canvas = |s: &crate::State| {
        crate::document_scene::rects(&s.doc.editor, page, s.active())
            .iter()
            .any(|rect| rect.node == child)
    };
    assert!(on_canvas(&s));

    s.toggle_hidden(child);
    assert!(!on_canvas(&s), "hidden is display:none, not a veil");
    let rows = s.visible_rows();
    let row = rows
        .iter()
        .find(|row| row.node == child)
        .expect("the rail still lists it, or there is no way back");
    assert!(row.hidden, "and the row knows, so the eye draws lit");

    s.toggle_hidden(child);
    assert!(on_canvas(&s), "the toggle is its own inverse");
    assert!(
        !s.doc
            .editor
            .document()
            .get(child, client::layout::CLASS)
            .unwrap_or_default()
            .contains("hidden"),
        "and the class is clean, not hidden-less-hidden",
    );
}

/// A locked layer cannot be hit on the canvas; the rail still selects it.
#[test]
fn a_locked_layer_is_not_clickable() {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(400.0, 300.0);
    let frame = s.doc.editor.selection().key().expect("the frame");
    let page = s.active_page().expect("a page");
    let rect = crate::document_scene::rects(&s.doc.editor, page, s.active())
        .into_iter()
        .find(|r| r.node == frame)
        .expect("laid out");
    let inset = crate::document_scene::INSET;
    let (x, y) = (rect.x + inset + rect.w / 2.0, rect.y + inset + rect.h / 2.0);

    assert_eq!(
        crate::document_scene::hit(&s.doc.editor, page, s.active(), x, y),
        Some(frame),
    );
    s.toggle_locked(frame);
    assert_ne!(
        crate::document_scene::hit(&s.doc.editor, page, s.active(), x, y),
        Some(frame),
        "the click falls through to what is behind the locked layer",
    );
    let rows = s.visible_rows();
    assert!(rows.iter().any(|row| row.node == frame && row.locked));

    s.toggle_locked(frame);
    assert_eq!(
        crate::document_scene::hit(&s.doc.editor, page, s.active(), x, y),
        Some(frame),
    );
}

/// While a rename is open, the live view mounts **exactly one** text input.
///
/// The header used to mount a second live field over the same `TextEdit`,
/// and two shown inputs both claiming the model's focus left Rune focusing
/// neither: the rail's rename drew a caret while every keystroke fell on the
/// floor. The inspector now mirrors the text; the rail keeps the one field.
#[test]
fn renaming_mounts_exactly_one_field() {
    fn inputs(e: &rune::El) -> usize {
        usize::from(e.key.as_deref() == Some("input"))
            + e.children.iter().map(inputs).sum::<usize>()
    }

    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");
    s.begin_rename(node);

    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    assert_eq!(
        inputs(&view),
        1,
        "one rename, one field: a second input over the same model steals \
         the focus the first one asked for",
    );
}
