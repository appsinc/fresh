//! The layout pass, against results a browser would produce.
//!
//! These are the check on `0034-auto-layout.md`'s central claim — that the
//! canvas and the generated code are the same engine. Every expected number
//! here is one CSS flexbox produces; none were read off our own output.

use client::layout::{CLASS, Rect, Space, solve};
use client::{Command, Editor, Place, ROOT};
use crdt::{NodeId, Op};
use doc::theme::Theme;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn theme() -> Theme {
    Theme::parse(
        r"
@theme {
  --spacing-0: 0px;
  --spacing-1: 4px;
  --spacing-2: 8px;
  --spacing-3: 12px;
  --spacing-4: 16px;
  --spacing-5: 20px;
  --spacing-6: 24px;
  --spacing-10: 40px;
  --spacing-20: 80px;
}
",
    )
}

/// Insert a node carrying `class` and return its id.
fn add(editor: &mut Editor, parent: NodeId, class: &str) -> NodeId {
    editor
        .run(Command::Insert {
            parent,
            place: Place::Last,
            props: alloc_props(class),
        })
        .expect("insert")
        .ops
        .iter()
        .find_map(|op| match op {
            Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("an insert produces an InsertNode")
}

fn alloc_props(class: &str) -> Vec<(String, String)> {
    vec![(CLASS.to_string(), class.to_string())]
}

fn find(rects: &[Rect], node: NodeId) -> Rect {
    *rects.iter().find(|r| r.node == node).expect("a rect")
}

#[test]
fn a_row_places_children_after_padding_and_gap() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row p-3 gap-2");
    let a = add(&mut editor, row, "w-10 h-5");
    let b = add(&mut editor, row, "w-10 h-5");

    let rects = solve(&editor, row, Space::Content, &theme());

    // 12 padding, 40 wide each, 8 gap: 12 + 40 + 8 + 40 + 12 = 112 by
    // 12 + 20 + 12 = 44. This is hug sizing, which is what Space::Content means.
    let frame = find(&rects, row);
    assert_eq!((frame.w, frame.h), (112.0, 44.0));
    assert_eq!((find(&rects, a).x, find(&rects, a).y), (12.0, 12.0));
    assert_eq!(find(&rects, b).x, 60.0);
    assert_eq!(find(&rects, b).y, 12.0);
}

#[test]
fn a_column_stacks_down_the_other_axis() {
    let mut editor = Editor::new(1);
    let col = add(&mut editor, ROOT, "flex flex-col gap-4");
    let a = add(&mut editor, col, "w-10 h-5");
    let b = add(&mut editor, col, "w-10 h-5");

    let rects = solve(&editor, col, Space::Content, &theme());
    assert_eq!(find(&rects, a).y, 0.0);
    assert_eq!(find(&rects, b).y, 36.0, "20 tall plus a 16 gap");
    assert_eq!(find(&rects, a).x, find(&rects, b).x, "same column");
}

#[test]
fn changing_a_childs_size_reflows_the_parent() {
    // The sentence `paths.md` asks for: *a frame with auto layout that reflows
    // when a child changes.* Nothing here touches the parent.
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row gap-2");
    let a = add(&mut editor, row, "w-10 h-5");
    add(&mut editor, row, "w-10 h-5");

    let before = find(&solve(&editor, row, Space::Content, &theme()), row);
    assert_eq!(before.w, 88.0);

    editor
        .run(Command::Set {
            node: a,
            key: CLASS.to_string(),
            value: "w-20 h-5".to_string(),
        })
        .expect("set");

    let after = find(&solve(&editor, row, Space::Content, &theme()), row);
    assert_eq!(after.w, 128.0, "the child grew by 40 and so did the frame");
}

#[test]
fn an_undo_reflows_back() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row gap-2");
    let a = add(&mut editor, row, "w-10 h-5");
    add(&mut editor, row, "w-10 h-5");
    let before = find(&solve(&editor, row, Space::Content, &theme()), row).w;

    editor
        .run(Command::Set {
            node: a,
            key: CLASS.to_string(),
            value: "w-20 h-5".to_string(),
        })
        .expect("set");
    editor.undo().expect("undo");

    assert_eq!(
        find(&solve(&editor, row, Space::Content, &theme()), row).w,
        before,
        "layout follows the document, so undo reflows for free"
    );
}

#[test]
fn fill_takes_the_free_space_along_the_parents_axis() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row w-[300px] h-10");
    let fixed = add(&mut editor, row, "w-10 h-5");
    let fill = add(&mut editor, row, "flex-1 h-5");

    let rects = solve(&editor, row, Space::Fixed(300.0, 40.0), &theme());
    assert_eq!(find(&rects, fixed).w, 40.0);
    assert_eq!(find(&rects, fill).w, 260.0, "300 less the fixed 40");
    assert_eq!(find(&rects, fill).x, 40.0);
}

#[test]
fn justify_between_pushes_children_to_the_ends() {
    let mut editor = Editor::new(1);
    let row = add(
        &mut editor,
        ROOT,
        "flex flex-row w-[300px] h-10 justify-between",
    );
    let a = add(&mut editor, row, "w-10 h-5");
    let b = add(&mut editor, row, "w-10 h-5");

    let rects = solve(&editor, row, Space::Fixed(300.0, 40.0), &theme());
    assert_eq!(find(&rects, a).x, 0.0);
    assert_eq!(find(&rects, b).x, 260.0);
}

#[test]
fn items_center_centres_on_the_cross_axis() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row h-[100px] items-center");
    let a = add(&mut editor, row, "w-10 h-5");

    let rects = solve(&editor, row, Space::Fixed(300.0, 100.0), &theme());
    assert_eq!(find(&rects, a).y, 40.0, "(100 - 20) / 2");
}

#[test]
fn nesting_accumulates_absolute_offsets() {
    // The classic failure: a tree that looks right one level deep and collapses
    // on the second, because the engine reports boxes relative to the parent.
    let mut editor = Editor::new(1);
    let outer = add(&mut editor, ROOT, "flex flex-row p-5");
    let inner = add(&mut editor, outer, "flex flex-row p-3");
    let leaf = add(&mut editor, inner, "w-10 h-5");

    let rects = solve(&editor, outer, Space::Content, &theme());
    assert_eq!(find(&rects, inner).x, 20.0);
    assert_eq!(find(&rects, leaf).x, 32.0, "20 outer padding plus 12 inner");
    assert_eq!(find(&rects, leaf).y, 32.0);
}

#[test]
fn rects_come_back_in_document_order() {
    // So a caller holding `tree::rows` and these can zip them without a lookup.
    let mut editor = Editor::new(1);
    let root = add(&mut editor, ROOT, "flex flex-col");
    let a = add(&mut editor, root, "w-10 h-5");
    let b = add(&mut editor, root, "w-10 h-5");

    let rects = solve(&editor, root, Space::Content, &theme());
    assert_eq!(
        rects.iter().map(|r| r.node).collect::<Vec<_>>(),
        vec![root, a, b]
    );
}

#[test]
fn a_frame_with_no_class_at_all_still_lays_out() {
    // A node a collaborator inserted before setting anything, or one an older
    // document never carried a class for. It must not panic and must not vanish.
    let mut editor = Editor::new(1);
    let root = add(&mut editor, ROOT, "");
    let child = editor
        .run(Command::Insert {
            parent: root,
            place: Place::Last,
            props: Vec::new(),
        })
        .expect("insert");
    let child = child
        .ops
        .iter()
        .find_map(|op| match op {
            Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("a node");

    let rects = solve(&editor, root, Space::Content, &theme());
    assert_eq!(rects.len(), 2);
    assert_eq!(find(&rects, child).w, 0.0);
}

#[test]
fn an_empty_document_solves_to_nothing_rather_than_panicking() {
    let editor = Editor::new(1);
    assert!(solve(&editor, 999_999, Space::Content, &theme()).is_empty());
}
