//! The layout pass, against results a browser would produce.
//!
//! These are the check on `0034-auto-layout.md`'s central claim — that the
//! canvas and the generated code are the same engine. Every expected number
//! here is one CSS flexbox produces; none were read off our own output.

use client::layout::{CLASS, Rect, Space, solve};
use client::{Command, Editor, Place, ROOT};
use crdt::{NodeId, Op};
use doc::resolve::Active;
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

    let rects = solve(&editor, row, Space::Content, Active::light(), &theme());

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

    let rects = solve(&editor, col, Space::Content, Active::light(), &theme());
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

    let before = find(
        &solve(&editor, row, Space::Content, Active::light(), &theme()),
        row,
    );
    assert_eq!(before.w, 88.0);

    editor
        .run(Command::Set {
            node: a,
            key: CLASS.to_string(),
            value: "w-20 h-5".to_string(),
        })
        .expect("set");

    let after = find(
        &solve(&editor, row, Space::Content, Active::light(), &theme()),
        row,
    );
    assert_eq!(after.w, 128.0, "the child grew by 40 and so did the frame");
}

#[test]
fn an_undo_reflows_back() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row gap-2");
    let a = add(&mut editor, row, "w-10 h-5");
    add(&mut editor, row, "w-10 h-5");
    let before = find(
        &solve(&editor, row, Space::Content, Active::light(), &theme()),
        row,
    )
    .w;

    editor
        .run(Command::Set {
            node: a,
            key: CLASS.to_string(),
            value: "w-20 h-5".to_string(),
        })
        .expect("set");
    editor.undo().expect("undo");

    assert_eq!(
        find(
            &solve(&editor, row, Space::Content, Active::light(), &theme()),
            row
        )
        .w,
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

    let rects = solve(
        &editor,
        row,
        Space::Fixed(300.0, 40.0),
        Active::light(),
        &theme(),
    );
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

    let rects = solve(
        &editor,
        row,
        Space::Fixed(300.0, 40.0),
        Active::light(),
        &theme(),
    );
    assert_eq!(find(&rects, a).x, 0.0);
    assert_eq!(find(&rects, b).x, 260.0);
}

#[test]
fn items_center_centres_on_the_cross_axis() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row h-[100px] items-center");
    let a = add(&mut editor, row, "w-10 h-5");

    let rects = solve(
        &editor,
        row,
        Space::Fixed(300.0, 100.0),
        Active::light(),
        &theme(),
    );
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

    let rects = solve(&editor, outer, Space::Content, Active::light(), &theme());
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

    let rects = solve(&editor, root, Space::Content, Active::light(), &theme());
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

    let rects = solve(&editor, root, Space::Content, Active::light(), &theme());
    assert_eq!(rects.len(), 2);
    assert_eq!(find(&rects, child).w, 0.0);
}

#[test]
fn an_empty_document_solves_to_nothing_rather_than_panicking() {
    let editor = Editor::new(1);
    assert!(solve(&editor, 999_999, Space::Content, Active::light(), &theme()).is_empty());
}

#[test]
fn fill_across_the_parents_axis_is_full_width_not_growth() {
    // The defect this is named for: `Fill` lowered to `flex-grow` on both axes,
    // so a `w-full` child of a **column** grew to own the column's whole
    // height and every sibling after it disappeared. Every other test passed.
    // It was found by looking at the render, so the test comes after the fix.
    let mut editor = Editor::new(1);
    let column = add(&mut editor, ROOT, "flex flex-col w-[200px] gap-2");
    let a = add(&mut editor, column, "w-full h-5");
    let b = add(&mut editor, column, "w-full h-5");

    let rects = solve(
        &editor,
        column,
        Space::Fixed(200.0, 400.0),
        Active::light(),
        &theme(),
    );
    assert_eq!(find(&rects, a).w, 200.0, "w-full is the parent's width");
    assert_eq!(find(&rects, a).h, 20.0, "and must not eat the main axis");
    assert_eq!(find(&rects, b).y, 28.0, "so the sibling still has a place");
    assert_eq!(
        find(&rects, column).h,
        48.0,
        "20 + 8 gap + 20, not the whole 400"
    );
}

#[test]
fn fill_along_the_parents_axis_still_grows() {
    // The other half, so a fix in one direction cannot silently break this.
    let mut editor = Editor::new(1);
    let column = add(&mut editor, ROOT, "flex flex-col h-[300px] w-10");
    let grower = add(&mut editor, column, "flex-1 w-10");
    add(&mut editor, column, "w-10 h-5");

    let rects = solve(
        &editor,
        column,
        Space::Fixed(40.0, 300.0),
        Active::light(),
        &theme(),
    );
    assert_eq!(find(&rects, grower).h, 280.0, "300 less the fixed 20");
}

#[test]
fn the_artboard_is_a_definite_containing_block_for_the_root() {
    // A percentage needs a definite containing block. The root has no parent,
    // so a `Fill` root resolved to `auto`, every `w-full` beneath it inherited
    // an indefinite width, and a frame with no children collapsed to **zero** —
    // laid out, present, and invisible. That is what `Button · Primary` was on
    // the canvas until this landed.
    let mut editor = Editor::new(1);
    let page = add(&mut editor, ROOT, "flex flex-col w-full p-3");
    let empty = add(&mut editor, page, "flex flex-row w-full h-5");

    let rects = solve(
        &editor,
        page,
        Space::Fixed(560.0, 640.0),
        Active::light(),
        &theme(),
    );
    assert_eq!(find(&rects, page).w, 560.0, "the root takes the artboard");
    assert_eq!(
        find(&rects, empty).w,
        536.0,
        "and a childless w-full frame is the content width, not zero"
    );
}

#[test]
fn a_hugging_root_still_hugs_inside_a_fixed_artboard() {
    // The other half: anchoring the root must not force every root to fill.
    let mut editor = Editor::new(1);
    let frame = add(&mut editor, ROOT, "flex flex-row w-fit p-3");
    add(&mut editor, frame, "w-10 h-5");

    let rects = solve(
        &editor,
        frame,
        Space::Fixed(560.0, 640.0),
        Active::light(),
        &theme(),
    );
    assert_eq!(find(&rects, frame).w, 64.0, "12 + 40 + 12");
}

#[test]
fn an_absolute_child_leaves_the_flow_and_its_insets_place_it() {
    let mut editor = Editor::new(1);
    let row = add(
        &mut editor,
        ROOT,
        "flex flex-row p-3 gap-2 w-[160px] h-[80px]",
    );
    let a = add(&mut editor, row, "w-10 h-5");
    let pinned = add(&mut editor, row, "absolute left-5 top-1 w-10 h-5");
    let b = add(&mut editor, row, "w-10 h-5");

    let rects = solve(&editor, row, Space::Content, Active::light(), &theme());

    // The pinned child sits where its insets say, against the parent's box,
    // the way CSS places an absolute child of a positioned parent.
    let p = find(&rects, pinned);
    assert_eq!((p.x, p.y), (20.0, 4.0));
    // And the flow children lay out as if it were not there: b follows a
    // directly across one gap.
    assert_eq!(find(&rects, a).x, 12.0);
    assert_eq!(find(&rects, b).x, 60.0);
}

#[test]
fn min_and_max_clamp_what_sizing_asks_for() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row w-[160px] h-[80px]");
    // Fill wants everything; max stops it. Hug wants nothing; min floors it.
    let capped = add(&mut editor, row, "flex-1 max-w-[40px] h-5");
    let floored = add(&mut editor, row, "min-w-[80px] h-5");

    let rects = solve(
        &editor,
        row,
        Space::Fixed(160.0, 80.0),
        Active::light(),
        &theme(),
    );
    assert_eq!(find(&rects, capped).w, 40.0);
    assert_eq!(find(&rects, floored).w, 80.0);
}

#[test]
fn align_self_overrides_the_parents_cross_axis() {
    let mut editor = Editor::new(1);
    let row = add(
        &mut editor,
        ROOT,
        "flex flex-row items-start w-[160px] h-[80px]",
    );
    let normal = add(&mut editor, row, "w-10 h-5");
    let dropped = add(&mut editor, row, "self-end w-10 h-5");

    let rects = solve(
        &editor,
        row,
        Space::Fixed(160.0, 80.0),
        Active::light(),
        &theme(),
    );
    assert_eq!(find(&rects, normal).y, 0.0);
    // h-5 is 20px against an 80px cross axis: self-end puts it at 60.
    assert_eq!(find(&rects, dropped).y, 60.0);
}

#[test]
fn order_rearranges_flow_without_moving_the_source() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row w-[160px] h-[80px]");
    let first_in_source = add(&mut editor, row, "order-2 w-10 h-5");
    let second_in_source = add(&mut editor, row, "order-1 w-10 h-5");

    let rects = solve(&editor, row, Space::Content, Active::light(), &theme());
    assert!(
        find(&rects, second_in_source).x < find(&rects, first_in_source).x,
        "order-1 draws before order-2 whatever the tree says",
    );
}

#[test]
fn grow_zero_holds_a_fill_child_at_its_size() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row w-[160px] h-[80px]");
    let stays = add(&mut editor, row, "w-10 h-5 grow-0");
    let takes = add(&mut editor, row, "flex-1 h-5");

    let rects = solve(
        &editor,
        row,
        Space::Fixed(160.0, 80.0),
        Active::light(),
        &theme(),
    );
    assert_eq!(find(&rects, stays).w, 40.0);
    assert_eq!(find(&rects, takes).w, 120.0);
}
