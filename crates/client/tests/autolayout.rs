//! The quality bar for convert to auto layout (0047, D-102): a converted
//! frame, re-solved through the real engine, lands within ±2px of the boxes
//! it was drawn with.
//!
//! The doc crate pins the inference on hand-computed geometry; these pins
//! hold the whole pipeline to it: real classes in, the plan, one
//! `Restructure`, and `rune-layout` deciding where everything actually goes.
//! A well-behaved fixture must land exactly; the jittered one within the
//! tolerance the engine states.

use client::layout::{CLASS, Rect, Space, solve};
use client::{Command, Editor, Place, ROOT};
use crdt::{NodeId, Op};
use doc::resolve::Active;
use doc::theme::Theme;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn add(editor: &mut Editor, parent: NodeId, class: &str) -> NodeId {
    editor
        .run(Command::Insert {
            parent,
            place: Place::Last,
            props: vec![
                ("tag".to_string(), "div".to_string()),
                (CLASS.to_string(), class.to_string()),
            ],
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

fn rects(editor: &Editor, frame: NodeId, w: f32, h: f32) -> Vec<Rect> {
    solve(
        editor,
        frame,
        Space::Fixed(w, h),
        Active::light(),
        &Theme::default(),
    )
}

/// Convert `frame` and return `(before, after)` rectangles.
fn converted(editor: &mut Editor, frame: NodeId, w: f32, h: f32) -> (Vec<Rect>, Vec<Rect>) {
    let theme = Theme::default();
    let before = rects(editor, frame, w, h);
    let root =
        client::autolayout::item(editor, frame, &before, &theme).expect("the frame has a rect");
    let plan = doc::autolayout::plan(&root, &theme).expect("the fixture converts");
    let command = client::autolayout::command(editor, &plan, &theme);
    editor.run(command).expect("the conversion applies");
    let after = rects(editor, frame, w, h);
    (before, after)
}

/// Every node present before and after must sit within `within` px.
fn assert_resolves(before: &[Rect], after: &[Rect], within: f32) {
    let mut compared = 0;
    for b in before {
        let Some(a) = after.iter().find(|a| a.node == b.node) else {
            continue;
        };
        for (axis, was, is) in [
            ("x", b.x, a.x),
            ("y", b.y, a.y),
            ("w", b.w, a.w),
            ("h", b.h, a.h),
        ] {
            assert!(
                (was - is).abs() <= within,
                "node {} drifted on {axis}: {was} became {is}",
                b.node,
            );
        }
        compared += 1;
    }
    assert!(compared >= 2, "the comparison must actually compare");
}

#[test]
fn a_clean_row_resolves_exactly() {
    let mut editor = Editor::new(1);
    let frame = add(&mut editor, ROOT, "w-[320px] h-[56px]");
    for left in [16.0, 68.0, 120.0] {
        add(
            &mut editor,
            frame,
            &format!("absolute left-[{left}px] top-[12px] w-[40px] h-[32px]"),
        );
    }
    let (before, after) = converted(&mut editor, frame, 320.0, 56.0);
    assert_resolves(&before, &after, 0.0);
}

#[test]
fn a_centred_column_resolves_exactly() {
    let mut editor = Editor::new(1);
    let frame = add(&mut editor, ROOT, "w-[200px] h-[150px]");
    for (left, top, w) in [(70.0, 10.0, 60.0), (50.0, 50.0, 100.0), (60.0, 90.0, 80.0)] {
        add(
            &mut editor,
            frame,
            &format!("absolute left-[{left}px] top-[{top}px] w-[{w}px] h-[30px]"),
        );
    }
    let (before, after) = converted(&mut editor, frame, 200.0, 150.0);
    assert_resolves(&before, &after, 0.0);
}

#[test]
fn jittered_gaps_resolve_within_the_stated_tolerance() {
    let mut editor = Editor::new(1);
    let frame = add(&mut editor, ROOT, "w-[142px] h-[40px]");
    for left in [0.0, 50.0, 102.0] {
        add(
            &mut editor,
            frame,
            &format!("absolute left-[{left}px] top-[0px] w-[40px] h-[40px]"),
        );
    }
    let (before, after) = converted(&mut editor, frame, 142.0, 40.0);
    assert_resolves(&before, &after, 2.0);
}

#[test]
fn a_banded_grid_resolves_exactly_through_its_wrappers() {
    let mut editor = Editor::new(1);
    let frame = add(&mut editor, ROOT, "w-[200px] h-[100px]");
    for (left, top) in [(10.0, 10.0), (60.0, 10.0), (10.0, 50.0), (60.0, 50.0)] {
        add(
            &mut editor,
            frame,
            &format!("absolute left-[{left}px] top-[{top}px] w-[40px] h-[20px]"),
        );
    }
    let (before, after) = converted(&mut editor, frame, 200.0, 100.0);
    assert_resolves(&before, &after, 0.0);
    // And the wrappers really exist: the frame now holds two rows.
    assert_eq!(editor.children(frame).len(), 2);
}

#[test]
fn a_row_of_cards_resolves_exactly_including_the_nested_frames() {
    let mut editor = Editor::new(1);
    let frame = add(&mut editor, ROOT, "w-[340px] h-[120px]");
    for left in [10.0, 120.0, 230.0] {
        let card = add(
            &mut editor,
            frame,
            &format!("absolute left-[{left}px] top-[10px] w-[100px] h-[100px]"),
        );
        add(
            &mut editor,
            card,
            "absolute left-[8px] top-[8px] w-[84px] h-[20px]",
        );
        add(
            &mut editor,
            card,
            "absolute left-[8px] top-[36px] w-[84px] h-[56px]",
        );
    }
    let (before, after) = converted(&mut editor, frame, 340.0, 120.0);
    assert_eq!(before.len(), 10, "frame, three cards, six leaves");
    assert_resolves(&before, &after, 0.0);
}

#[test]
fn one_undo_resolves_back_to_the_original_boxes() {
    let mut editor = Editor::new(1);
    let frame = add(&mut editor, ROOT, "w-[320px] h-[56px]");
    for left in [16.0, 68.0, 120.0] {
        add(
            &mut editor,
            frame,
            &format!("absolute left-[{left}px] top-[12px] w-[40px] h-[32px]"),
        );
    }
    editor.clear_history();
    let (before, _) = converted(&mut editor, frame, 320.0, 56.0);
    assert_eq!(editor.history().undo_depth(), 1, "one step to unwind");
    editor.undo().expect("one undo");
    let restored = rects(&editor, frame, 320.0, 56.0);
    assert_eq!(before, restored, "no trace of the conversion");
}
