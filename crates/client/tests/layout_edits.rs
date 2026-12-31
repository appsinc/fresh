//! Layout edits: a command in, a reflow out, and an undo that puts it back.

use client::layout::{CLASS, Change, Space, change, layout_of, solve, to_auto_layout};
use client::{Command, Editor, Place, ROOT};
use crdt::{NodeId, Op};
use doc::layout::{Align, Axis, Dim, Justify, Sizing};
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
  --spacing-3: 12px;
  --spacing-4: 16px;
  --spacing-6: 24px;
  --spacing-10: 40px;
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
        .expect("an insert")
}

fn width_of(editor: &Editor, node: NodeId) -> f32 {
    solve(editor, node, Space::Content, Active::light(), &theme())
        .into_iter()
        .find(|r| r.node == node)
        .expect("a rect")
        .w
}

#[test]
fn setting_a_gap_reflows_and_undo_puts_it_back() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row gap-2");
    add(&mut editor, row, "w-10 h-5");
    add(&mut editor, row, "w-10 h-5");
    let before = width_of(&editor, row);
    assert_eq!(before, 88.0);

    let command = change(&editor, row, Change::Gap(24.0), &theme());
    editor.run(command).expect("gap");
    assert_eq!(width_of(&editor, row), 104.0, "the 8 gap became 24");

    editor.undo().expect("undo");
    assert_eq!(width_of(&editor, row), before);
}

#[test]
fn a_layout_edit_is_a_set_on_class_and_nothing_else() {
    // There is no layout-mutation path beside the command set, which is what
    // makes undo, sync and MCP see the same edit.
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex gap-2");
    match change(&editor, row, Change::Padding(16.0), &theme()) {
        Command::Set { node, key, .. } => {
            assert_eq!(node, row);
            assert_eq!(key, CLASS);
        }
        other => panic!("a layout edit must be a Set: {other:?}"),
    }
}

#[test]
fn an_edit_replaces_its_own_utility_and_leaves_the_others() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row gap-2 p-3 items-center");
    let command = change(&editor, row, Change::Gap(16.0), &theme());
    editor.run(command).expect("gap");

    let class = editor.document().get(row, CLASS).expect("a class");
    assert!(class.contains("gap-4"), "{class}");
    assert!(
        !class.contains("gap-2"),
        "the old gap must be gone: {class}"
    );
    assert!(class.contains("p-3"), "{class}");
    assert!(class.contains("items-center"), "{class}");
}

#[test]
fn every_change_variant_round_trips_through_the_document() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex");
    let theme = theme();

    for (edit, check) in [
        (
            Change::Direction(Axis::Column),
            Box::new(|l: &doc::Layout| l.axis == Axis::Column) as Box<dyn Fn(&doc::Layout) -> bool>,
        ),
        (
            Change::Align(Align::Center),
            Box::new(|l: &doc::Layout| l.align == Align::Center),
        ),
        (
            Change::Justify(Justify::Between),
            Box::new(|l: &doc::Layout| l.justify == Justify::Between),
        ),
        (
            Change::Gap(16.0),
            Box::new(|l: &doc::Layout| l.gap == (16.0, 16.0)),
        ),
        (
            Change::Padding(24.0),
            Box::new(|l: &doc::Layout| l.padding == [24.0; 4]),
        ),
        (
            Change::Size(Dim::Width, Sizing::Fixed(40.0)),
            Box::new(|l: &doc::Layout| l.width == Sizing::Fixed(40.0)),
        ),
    ] {
        let command = change(&editor, row, edit, &theme);
        editor.run(command).expect("edit");
        let layout = layout_of(&editor, row, Axis::Row, Active::light(), &theme);
        assert!(check(&layout), "{edit:?} did not survive: {layout:?}");
    }
}

#[test]
fn converting_a_block_frame_infers_a_column() {
    // A block frame stacks its children down the page, so reading the
    // arrangement it already has gives a column.
    let mut editor = Editor::new(1);
    let frame = add(&mut editor, ROOT, "");
    add(&mut editor, frame, "w-10 h-5");
    add(&mut editor, frame, "w-10 h-5");

    let command = to_auto_layout(&editor, frame, &theme()).expect("a conversion");
    editor.run(command).expect("convert");

    let layout = layout_of(&editor, frame, Axis::Row, Active::light(), &theme());
    assert!(layout.flex);
    assert_eq!(layout.axis, Axis::Column);
}

#[test]
fn converting_guesses_nothing_but_the_direction() {
    // The layout inference D-033 and D-037 both declined. A conversion that
    // invented a gap because the children sat that far apart would be the tool
    // making up a design decision.
    let mut editor = Editor::new(1);
    let frame = add(&mut editor, ROOT, "");
    add(&mut editor, frame, "w-10 h-5");
    add(&mut editor, frame, "w-10 h-5");

    let command = to_auto_layout(&editor, frame, &theme()).expect("a conversion");
    editor.run(command).expect("convert");

    let layout = layout_of(&editor, frame, Axis::Row, Active::light(), &theme());
    assert_eq!(layout.gap, (0.0, 0.0));
    assert_eq!(layout.padding, [0.0; 4]);
}

#[test]
fn a_frame_that_is_already_auto_layout_offers_no_conversion() {
    // So the control is disabled rather than pushing a no-op onto undo.
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row");
    assert!(to_auto_layout(&editor, row, &theme()).is_none());
}

#[test]
fn fill_is_written_against_the_parents_axis() {
    let theme = theme();
    let mut editor = Editor::new(1);

    let row = add(&mut editor, ROOT, "flex flex-row");
    let in_row = add(&mut editor, row, "");
    let command = change(
        &editor,
        in_row,
        Change::Size(Dim::Width, Sizing::Fill),
        &theme,
    );
    editor.run(command).expect("fill");
    assert!(
        editor
            .document()
            .get(in_row, CLASS)
            .expect("class")
            .contains("flex-1"),
        "width fill in a row grows"
    );

    let column = add(&mut editor, ROOT, "flex flex-col");
    let in_column = add(&mut editor, column, "");
    let command = change(
        &editor,
        in_column,
        Change::Size(Dim::Width, Sizing::Fill),
        &theme,
    );
    editor.run(command).expect("fill");
    assert!(
        editor
            .document()
            .get(in_column, CLASS)
            .expect("class")
            .contains("w-full"),
        "width fill in a column stretches"
    );
}

#[test]
fn wrap_implies_a_horizontal_run_and_clears_cleanly() {
    use doc::layout::Wrap;
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-col gap-2");

    let command = change(&editor, row, Change::Wrap(Wrap::Wrap), &theme());
    editor.run(command).expect("wrap");
    let class = editor.document().get(row, CLASS).expect("a class");
    assert!(class.contains("flex-wrap"), "{class}");
    assert!(
        class.contains("flex-row") && !class.contains("flex-col"),
        "wrap is a horizontal run, as Figma reads it: {class}",
    );

    let command = change(&editor, row, Change::Wrap(Wrap::None), &theme());
    editor.run(command).expect("unwrap");
    let class = editor.document().get(row, CLASS).expect("a class");
    assert!(
        !class.contains("flex-wrap") && !class.contains("flex-nowrap"),
        "off is absence, not a nowrap left behind: {class}",
    );
}

#[test]
fn choosing_a_direction_ends_wrapping() {
    use doc::layout::Wrap;
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row gap-2");
    let command = change(&editor, row, Change::Wrap(Wrap::Wrap), &theme());
    editor.run(command).expect("wrap");

    let command = change(&editor, row, Change::Direction(Axis::Column), &theme());
    editor.run(command).expect("direction");
    let class = editor.document().get(row, CLASS).expect("a class");
    assert!(class.contains("flex-col"), "{class}");
    assert!(
        !class.contains("flex-wrap"),
        "a direction choice leaves wrap mode: {class}",
    );
}

#[test]
fn the_anchor_pad_sets_both_axes_in_one_command() {
    let mut editor = Editor::new(1);
    let row = add(&mut editor, ROOT, "flex flex-row gap-2 items-start");
    let command = change(
        &editor,
        row,
        Change::Anchor(Align::Center, Justify::End),
        &theme(),
    );
    editor.run(command).expect("anchor");
    let class = editor.document().get(row, CLASS).expect("a class");
    assert!(class.contains("items-center"), "{class}");
    assert!(class.contains("justify-end"), "{class}");
    assert!(!class.contains("items-start"), "{class}");

    editor.undo().expect("undo");
    let class = editor.document().get(row, CLASS).expect("a class");
    assert!(
        class.contains("items-start") && !class.contains("justify-end"),
        "one press is one undo step: {class}",
    );
}

/// The typography lengths: written as exact arbitrary pixels, cleared back
/// to the absence, and always a class the subset accepts.
#[test]
fn leading_tracking_and_indent_write_and_clear_their_families() {
    let mut editor = Editor::new(1);
    let node = add(&mut editor, ROOT, "flex p-2 leading-[20px]");
    let theme = theme();

    let run = |editor: &mut Editor, c: Change| {
        let command = change(editor, node, c, &theme);
        editor.run(command).expect("applies");
    };
    let class = |editor: &Editor| {
        editor
            .document()
            .get(node, CLASS)
            .unwrap_or_default()
            .to_owned()
    };

    run(&mut editor, Change::Leading(Some(28.0)));
    assert!(
        class(&editor).contains("leading-[28px]"),
        "{}",
        class(&editor)
    );
    assert!(
        !class(&editor).contains("leading-[20px]"),
        "like replaced like: {}",
        class(&editor),
    );

    run(&mut editor, Change::Tracking(Some(-0.5)));
    assert!(
        class(&editor).contains("tracking-[-0.5px]"),
        "{}",
        class(&editor)
    );

    run(&mut editor, Change::Indent(Some(24.0)));
    assert!(
        class(&editor).contains("indent-[24px]"),
        "{}",
        class(&editor)
    );

    // The parser's own verdict on every written token: a stored class the
    // subset rejects is a write the canvas silently ignores.
    let (_, report) = doc::class::parse(&class(&editor), &theme);
    assert!(report.rejects().is_empty(), "{:?}", report.rejects());

    // Zero tracking is CSS normal: the absence. None clears the others.
    run(&mut editor, Change::Tracking(Some(0.0)));
    assert!(!class(&editor).contains("tracking"), "{}", class(&editor));
    run(&mut editor, Change::Leading(None));
    assert!(!class(&editor).contains("leading"), "{}", class(&editor));
    run(&mut editor, Change::Indent(None));
    assert!(!class(&editor).contains("indent"), "{}", class(&editor));
    assert!(class(&editor).contains("p-2"), "the padding survived");
}
