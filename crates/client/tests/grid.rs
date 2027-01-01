//! Grid layout mode (D-054), against results a browser would produce.
//!
//! The same contract as `layout.rs`: every expected number here is one CSS
//! grid produces in Chrome, computed by hand from the track algorithm; none
//! were read off our own output. The canvas and the generated code must be
//! the same engine, and these pins are what hold the grid half of that claim.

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
  --spacing-2: 8px;
  --spacing-4: 16px;
}
",
    )
}

fn add(editor: &mut Editor, parent: NodeId, class: &str) -> NodeId {
    editor
        .run(Command::Insert {
            parent,
            place: Place::Last,
            props: vec![(CLASS.to_string(), class.to_string())],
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

fn find(rects: &[Rect], node: NodeId) -> Rect {
    *rects.iter().find(|r| r.node == node).expect("a rect")
}

/// Three `1fr` columns in 320px with a 10px gap: Chrome gives each track
/// (320 - 20) / 3 = 100, so the children land at x = 0, 110, 220, and the
/// fourth wraps to the second row below the 40px first row plus the gap.
#[test]
fn three_columns_place_children_where_chrome_does() {
    let mut editor = Editor::new(1);
    let grid = add(
        &mut editor,
        ROOT,
        "grid grid-cols-3 gap-[10px] w-[320px] h-[200px]",
    );
    let a = add(&mut editor, grid, "h-[40px]");
    let b = add(&mut editor, grid, "h-[40px]");
    let c = add(&mut editor, grid, "h-[40px]");
    let d = add(&mut editor, grid, "h-[40px]");

    let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());

    let a = find(&rects, a);
    assert_eq!((a.x, a.y, a.w, a.h), (0.0, 0.0, 100.0, 40.0));
    assert_eq!((find(&rects, b).x, find(&rects, b).y), (110.0, 0.0));
    assert_eq!((find(&rects, c).x, find(&rects, c).y), (220.0, 0.0));
    // Row-major auto-placement: the fourth child is the second row's first
    // cell. The two auto rows stretch into the definite 200px height
    // (align-content normal behaves as stretch in a grid): free space is
    // 200 - 40 - 40 - 10 = 110, 55 to each row, so row two starts at
    // 40 + 55 + 10 = 105. Chrome agrees; the first draft of this test did
    // not, which is why the arithmetic is written out.
    assert_eq!((find(&rects, d).x, find(&rects, d).y), (0.0, 105.0));
}

/// Gap and padding are the same fields flex uses: a padded grid starts its
/// first track after the padding box, exactly where Chrome puts it.
#[test]
fn padding_and_gap_are_shared_with_flex() {
    let mut editor = Editor::new(1);
    // (300 - 2*12 - 8) / 2 = 134 per track.
    let grid = add(
        &mut editor,
        ROOT,
        "grid grid-cols-2 gap-2 p-[12px] w-[300px]",
    );
    let a = add(&mut editor, grid, "h-[40px]");
    let b = add(&mut editor, grid, "h-[40px]");

    let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
    let a = find(&rects, a);
    assert_eq!((a.x, a.y, a.w), (12.0, 12.0, 134.0));
    assert_eq!(find(&rects, b).x, 12.0 + 134.0 + 8.0);
}

/// `col-span-2` in a three-column grid covers two tracks and the gap between
/// them: 100 + 10 + 100 = 210.
#[test]
fn a_span_covers_its_tracks_and_the_gap_between() {
    let mut editor = Editor::new(1);
    let grid = add(&mut editor, ROOT, "grid grid-cols-3 gap-[10px] w-[320px]");
    let wide = add(&mut editor, grid, "col-span-2 h-[40px]");
    let rest = add(&mut editor, grid, "h-[40px]");

    let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
    let wide = find(&rects, wide);
    assert_eq!((wide.x, wide.w), (0.0, 210.0));
    assert_eq!(find(&rects, rest).x, 220.0);
}

/// `col-span-full` is `1 / -1`: every explicit track, whatever the count.
#[test]
fn span_full_covers_the_whole_row() {
    let mut editor = Editor::new(1);
    let grid = add(&mut editor, ROOT, "grid grid-cols-3 gap-[10px] w-[320px]");
    let banner = add(&mut editor, grid, "col-span-full h-[40px]");
    let below = add(&mut editor, grid, "h-[40px]");

    let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
    assert_eq!(find(&rects, banner).w, 320.0);
    assert_eq!((find(&rects, below).x, find(&rects, below).y), (0.0, 50.0));
}

/// Explicit lines: `col-start-2` places into the second track, and a start
/// with an end covers the lines between them. `row-span-2` with explicit
/// rows covers both row tracks.
#[test]
fn explicit_lines_place_like_chrome() {
    let mut editor = Editor::new(1);
    let grid = add(&mut editor, ROOT, "grid grid-cols-3 gap-[10px] w-[320px]");
    let second = add(&mut editor, grid, "col-start-2 h-[40px]");
    let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
    assert_eq!(find(&rects, second).x, 110.0);

    let mut editor = Editor::new(1);
    let grid = add(&mut editor, ROOT, "grid grid-cols-3 gap-[10px] w-[320px]");
    let wide = add(&mut editor, grid, "col-start-2 col-end-4 h-[40px]");
    let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
    let wide = find(&rects, wide);
    assert_eq!((wide.x, wide.w), (110.0, 210.0));

    let mut editor = Editor::new(1);
    let grid = add(
        &mut editor,
        ROOT,
        "grid grid-cols-2 grid-rows-2 gap-[10px] w-[210px] h-[210px]",
    );
    let tall = add(&mut editor, grid, "row-span-2");
    let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
    let tall = find(&rects, tall);
    // Rows: (210 - 10) / 2 = 100 each; spanning both covers 210.
    assert_eq!((tall.y, tall.h), (0.0, 210.0));
    assert_eq!(tall.w, 100.0);
}

/// The one auto-fit template: `minmax(200px,1fr)` in 500px with a 10px gap
/// fits floor((500 + 10) / (200 + 10)) = 2 tracks of (500 - 10) / 2 = 245,
/// which is Chrome's repeat-to-fill arithmetic.
#[test]
fn auto_fit_fits_as_many_minimums_as_the_box_holds() {
    let mut editor = Editor::new(1);
    let grid = add(
        &mut editor,
        ROOT,
        "grid grid-cols-[repeat(auto-fit,minmax(200px,1fr))] gap-[10px] w-[500px]",
    );
    let a = add(&mut editor, grid, "h-[40px]");
    let b = add(&mut editor, grid, "h-[40px]");
    let c = add(&mut editor, grid, "h-[40px]");

    let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
    assert_eq!((find(&rects, a).x, find(&rects, a).w), (0.0, 245.0));
    assert_eq!(find(&rects, b).x, 255.0);
    // The third wraps: only two tracks fit.
    assert_eq!((find(&rects, c).x, find(&rects, c).y), (0.0, 50.0));
}

/// `place-items-center` centres every child in its own cell, both axes.
#[test]
fn place_items_centres_in_the_cell() {
    let mut editor = Editor::new(1);
    let grid = add(
        &mut editor,
        ROOT,
        "grid grid-cols-2 grid-rows-1 place-items-center w-[200px] h-[100px]",
    );
    let a = add(&mut editor, grid, "w-[20px] h-[20px]");
    let b = add(&mut editor, grid, "w-[20px] h-[20px]");

    let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
    // 100 by 100 cells; a 20px child centres at (100 - 20) / 2 = 40.
    assert_eq!((find(&rects, a).x, find(&rects, a).y), (40.0, 40.0));
    assert_eq!((find(&rects, b).x, find(&rects, b).y), (140.0, 40.0));
}

/// `place-self-end` overrides the container's alignment for one child only.
#[test]
fn place_self_overrides_for_one_child() {
    let mut editor = Editor::new(1);
    let grid = add(
        &mut editor,
        ROOT,
        "grid grid-cols-2 grid-rows-1 place-items-start w-[200px] h-[100px]",
    );
    let corner = add(&mut editor, grid, "place-self-end w-[20px] h-[20px]");
    let plain = add(&mut editor, grid, "w-[20px] h-[20px]");

    let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
    assert_eq!(
        (find(&rects, corner).x, find(&rects, corner).y),
        (80.0, 80.0)
    );
    assert_eq!((find(&rects, plain).x, find(&rects, plain).y), (100.0, 0.0));
}

/// A new child appends as the next cell: auto-placement is row-major and
/// document order, which is what makes "insert into a grid" need no position
/// at all. Five children in two columns put the fifth at row three.
#[test]
fn appended_children_fill_cells_in_document_order() {
    let mut editor = Editor::new(1);
    let grid = add(&mut editor, ROOT, "grid grid-cols-2 gap-[10px] w-[210px]");
    let mut nodes = Vec::new();
    for _ in 0..5 {
        nodes.push(add(&mut editor, grid, "h-[40px]"));
    }

    let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
    let expect = [
        (0.0, 0.0),
        (110.0, 0.0),
        (0.0, 50.0),
        (110.0, 50.0),
        (0.0, 100.0),
    ];
    for (node, (x, y)) in nodes.iter().zip(expect) {
        let rect = find(&rects, *node);
        assert_eq!((rect.x, rect.y), (x, y));
    }
}

/// A grid with no explicit rows stretches its auto rows into a definite
/// height, because grid's default `align-content: normal` behaves as
/// stretch in Chrome; `place-content-start` turns that off and the row
/// keeps its content height.
#[test]
fn place_content_start_stops_the_auto_row_stretching() {
    let stretched = {
        let mut editor = Editor::new(1);
        let grid = add(&mut editor, ROOT, "grid grid-cols-2 w-[200px] h-[200px]");
        let child = add(&mut editor, grid, "h-auto");
        let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
        find(&rects, child).h
    };
    let packed = {
        let mut editor = Editor::new(1);
        let grid = add(
            &mut editor,
            ROOT,
            "grid grid-cols-2 place-content-start w-[200px] h-[200px]",
        );
        let child = add(&mut editor, grid, "h-[40px]");
        let rects = solve(&editor, grid, Space::Content, Active::light(), &theme());
        find(&rects, child).h
    };
    assert_eq!(stretched, 200.0, "an auto row stretches into free space");
    assert_eq!(packed, 40.0, "place-content-start packs the row instead");
}
