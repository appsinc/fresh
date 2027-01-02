//! Grid mode in the editor (D-054): insertion appends as the next cell, and
//! the drag-reorder model that exists for flex children holds for grid ones.
//!
//! Beside `drag_tests.rs` rather than in it, for the 800-line cap.

fn insert(s: &mut crate::State, parent: crdt::NodeId, class: &str) -> crdt::NodeId {
    let applied = s
        .doc
        .run(client::Command::Insert {
            parent,
            place: client::Place::Last,
            props: vec![
                (client::tree::TAG.to_string(), "div".to_owned()),
                (client::layout::CLASS.to_string(), class.to_owned()),
            ],
        })
        .expect("the insert lands");
    applied
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("a node id")
}

/// A tool insert into a grid parent appends as the next cell: no absolute
/// position, no insets, just the next slot in document order, which the
/// solver turns into the next cell.
#[test]
fn inserting_into_a_grid_parent_appends_as_the_next_cell() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let grid = insert(&mut s, page, "grid grid-cols-2 gap-[10px] w-[410px]");
    let first = insert(&mut s, grid, "h-[80px] bg-line");

    s.doc.editor.selection_mut().select(grid);
    s.tool = crate::tools::Tool::Frame;
    s.insert_here();

    let children = s.doc.editor.children(grid);
    assert_eq!(children.len(), 2, "the tool inserted into the selection");
    assert_eq!(children[0], first);
    let made = children[1];

    let class = s
        .doc
        .editor
        .document()
        .get(made, client::layout::CLASS)
        .unwrap_or_default()
        .to_owned();
    for family in ["absolute", "left-", "top-", "inset"] {
        assert!(
            !class.contains(family),
            "a grid cell needs no position, found {family} in: {class}",
        );
    }

    // And the solver puts it in the second cell, beside the first: two
    // 200px tracks with a 10px gap start at 0 and 210.
    let boxes =
        crate::document_scene::rects(&s.doc.editor, s.active_page().expect("a page"), s.active());
    let first_box = boxes.iter().find(|r| r.node == first).expect("laid out");
    let made_box = boxes.iter().find(|r| r.node == made).expect("laid out");
    assert_eq!(
        made_box.x - first_box.x,
        210.0,
        "the next cell, not a stack"
    );
    assert_eq!(made_box.y, first_box.y, "same row");
}

/// Reordering inside a grid parent is the same gesture and the same ops as
/// inside a flex row: a Move of the child among its siblings, never a class
/// write. The cells follow document order, so moving *is* re-placing.
#[test]
fn reorder_inside_a_grid_writes_the_same_child_order_ops() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let grid = insert(&mut s, page, "grid grid-cols-3 gap-[10px] w-[320px]");
    let first = insert(&mut s, grid, "h-[80px] bg-line");
    let second = insert(&mut s, grid, "h-[80px] bg-muted");
    let third = insert(&mut s, grid, "h-[80px] bg-ink");
    assert_eq!(s.doc.editor.children(grid), vec![first, second, third]);

    let class_before = s
        .doc
        .editor
        .document()
        .get(third, client::layout::CLASS)
        .unwrap_or_default()
        .to_owned();

    // The third cell, dragged onto the leading edge of the first: the same
    // edge-band reading a flex row gives, because the grid's flow is
    // row-major and the parent's axis defaults to Row.
    let boxes =
        crate::document_scene::rects(&s.doc.editor, s.active_page().expect("a page"), s.active());
    let target = boxes.iter().find(|r| r.node == first).expect("laid out");
    let inset = crate::document_scene::INSET;
    s.doc.editor.selection_mut().select(third);
    s.move_selection_to(target.x + inset + target.w * 0.05, target.y + inset + 4.0);

    assert_eq!(
        s.doc.editor.children(grid),
        vec![third, first, second],
        "the drop landed before the cell it was dropped on",
    );
    let class_after = s
        .doc
        .editor
        .document()
        .get(third, client::layout::CLASS)
        .unwrap_or_default();
    assert_eq!(
        class_before, class_after,
        "a reorder is a Move, never a class write",
    );
}

/// Typing into the Cols field writes the track count: the keyboard path
/// (focus walk, digits, Enter) lands in the class string like every other
/// field, so grid mode is not a mouse-only feature.
#[test]
fn typing_a_column_count_writes_grid_cols() {
    use rune::Key;
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let grid = insert(&mut s, page, "grid grid-cols-2 gap-[10px] w-[410px]");
    s.doc.editor.selection_mut().select(grid);
    s.field = 0;
    for _ in 0..crate::inspector::focus_rows(&s.doc.editor).len() {
        if matches!(
            crate::inspector::focus_rows(&s.doc.editor).get(s.field),
            Some(crate::inspector::Focus::Layout(
                crate::inspector::Field::GridCols
            ))
        ) {
            break;
        }
        crate::navigate(&mut s, &Key::Tab);
    }

    crate::navigate(&mut s, &Key::Text("5".into()));
    crate::navigate(&mut s, &Key::Enter);

    let class = s
        .doc
        .editor
        .document()
        .get(grid, client::layout::CLASS)
        .unwrap_or_default();
    assert!(class.contains("grid-cols-5"), "{class}");
}
