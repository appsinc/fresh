//! The theme as a node, and a mode the canvas obeys.

use client::layout::{CLASS, Space, layout_of, solve};
use client::{Command, Editor, Place, ROOT, paint, theme};
use crdt::{NodeId, Op};
use doc::Axis;
use doc::resolve::Active;
use doc::theme::Namespace;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const TOKENS: &[(Namespace, &str, &str)] = &[
    (Namespace::Color, "page", "#FFFFFF"),
    (Namespace::Color, "ink", "#18181B"),
    (Namespace::Color, "brand", "#2563EB"),
    (Namespace::Spacing, "2", "8px"),
    (Namespace::Spacing, "4", "16px"),
];

fn seeded() -> Editor {
    let mut editor = Editor::new(1);
    editor.run(theme::create(TOKENS)).expect("a theme");
    editor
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

#[test]
fn the_theme_is_a_node_and_the_layer_tree_does_not_show_it() {
    // A layer panel shows layers. The theme is a node so that editing it is a
    // command, not so that a designer can select and delete their variables.
    let mut editor = seeded();
    add(&mut editor, ROOT, "flex");

    assert!(theme::node(&editor).is_some(), "the theme node exists");
    let rows = client::tree::rows(&editor);
    assert_eq!(rows.len(), 1, "one layer, not two: {rows:?}");
}

#[test]
fn a_document_with_no_theme_resolves_nothing_rather_than_borrowing_ours() {
    // An empty document, or one from before the theme existed. Substituting
    // the editor's own tokens would make every such document look like our
    // design system, which is a lie the user never asked for.
    let mut editor = Editor::new(1);
    let node = add(&mut editor, ROOT, "bg-page");
    assert!(theme::node(&editor).is_none());
    assert_eq!(
        paint::fill(&editor, node, Active::light(), &theme::of(&editor)),
        paint::NONE
    );
}

#[test]
fn a_variable_resolves_to_a_colour_the_canvas_can_paint() {
    let mut editor = seeded();
    let node = add(&mut editor, ROOT, "bg-brand");
    let fill = paint::fill(&editor, node, Active::light(), &theme::of(&editor));
    // #2563EB, straight sRGB.
    assert!((fill[0] - 37.0 / 255.0).abs() < 1e-6, "{fill:?}");
    assert!((fill[1] - 99.0 / 255.0).abs() < 1e-6, "{fill:?}");
    assert!((fill[2] - 235.0 / 255.0).abs() < 1e-6, "{fill:?}");
    assert_eq!(fill[3], 1.0);
}

#[test]
fn the_mode_switch_changes_what_the_canvas_paints() {
    // The sentence `paths.md` asks for: *a variable resolving through a mode
    // switch, visible in the canvas.* Not one class string changes.
    let mut editor = seeded();
    let node = add(&mut editor, ROOT, "bg-page dark:bg-ink");
    let theme = theme::of(&editor);
    let before = editor.document().get(node, CLASS).map(str::to_string);

    let light = paint::fill(&editor, node, Active::light(), &theme);
    let dark = paint::fill(&editor, node, Active::dark(), &theme);

    assert_ne!(light, dark, "the mode must change the paint");
    assert_eq!(light[0], 1.0, "page is white: {light:?}");
    assert!(dark[0] < 0.2, "ink is near-black: {dark:?}");
    assert_eq!(
        editor.document().get(node, CLASS).map(str::to_string),
        before,
        "and must do it without touching the document"
    );
}

#[test]
fn a_mode_can_change_layout_and_not_only_colour() {
    // Wiring the resolver in only at the paint step would silently make modes
    // a colour feature. `dark:flex-col` is as valid as `dark:bg-ink`.
    let mut editor = seeded();
    let frame = add(&mut editor, ROOT, "flex flex-row dark:flex-col");
    let theme = theme::of(&editor);
    assert_eq!(
        layout_of(&editor, frame, Axis::Row, Active::light(), &theme).axis,
        Axis::Row
    );
    assert_eq!(
        layout_of(&editor, frame, Axis::Row, Active::dark(), &theme).axis,
        Axis::Column
    );
}

#[test]
fn a_mode_that_changes_layout_reflows_the_canvas() {
    let mut editor = seeded();
    let frame = add(&mut editor, ROOT, "flex flex-row dark:flex-col gap-2");
    add(&mut editor, frame, "w-4 h-4");
    add(&mut editor, frame, "w-4 h-4");
    let theme = theme::of(&editor);

    let wide = solve(&editor, frame, Space::Content, Active::light(), &theme);
    let tall = solve(&editor, frame, Space::Content, Active::dark(), &theme);
    let frame_of = |rects: &[client::Rect]| *rects.iter().find(|r| r.node == frame).unwrap();

    assert!(frame_of(&wide).w > frame_of(&wide).h, "a row is wider");
    assert!(frame_of(&tall).h > frame_of(&tall).w, "a column is taller");
}

#[test]
fn setting_a_variable_repaints_every_node_that_uses_it() {
    // What a variable *is*: one value, many consumers. Two nodes, one edit.
    let mut editor = seeded();
    let a = add(&mut editor, ROOT, "bg-brand");
    let b = add(&mut editor, ROOT, "bg-brand");
    let before = paint::fill(&editor, a, Active::light(), &theme::of(&editor));

    let command = theme::set(&editor, Namespace::Color, "brand", "#DC2626").expect("a theme");
    editor.run(command).expect("set");

    let after_a = paint::fill(&editor, a, Active::light(), &theme::of(&editor));
    let after_b = paint::fill(&editor, b, Active::light(), &theme::of(&editor));
    assert_ne!(after_a, before);
    assert_eq!(after_a, after_b, "both consumers moved together");
}

#[test]
fn a_variable_edit_is_undoable_like_any_other() {
    let mut editor = seeded();
    let node = add(&mut editor, ROOT, "bg-brand");
    let before = paint::fill(&editor, node, Active::light(), &theme::of(&editor));

    let command = theme::set(&editor, Namespace::Color, "brand", "#DC2626").expect("a theme");
    editor.run(command).expect("set");
    editor.undo().expect("undo");

    assert_eq!(
        paint::fill(&editor, node, Active::light(), &theme::of(&editor)),
        before
    );
}

#[test]
fn a_variable_edit_is_a_set_and_nothing_more() {
    // The four ops stay four (D-035). A variable is not a new kind of thing.
    let editor = seeded();
    match theme::set(&editor, Namespace::Color, "brand", "#000000").expect("a theme") {
        Command::Set { key, .. } => assert_eq!(key, "--color-brand"),
        other => panic!("a variable edit must be a Set: {other:?}"),
    }
}

#[test]
fn setting_a_variable_on_a_document_with_no_theme_offers_no_command() {
    // So the control is disabled rather than silently doing nothing.
    let editor = Editor::new(1);
    assert!(theme::set(&editor, Namespace::Color, "brand", "#000000").is_none());
}

#[test]
fn the_document_serialises_its_own_theme_css() {
    let editor = seeded();
    let css = theme::to_css(&editor);
    assert!(css.starts_with("@theme {"), "{css}");
    assert!(css.contains("--color-brand: #2563EB;"), "{css}");
    assert!(css.contains("--spacing-4: 16px;"), "{css}");
}

#[test]
fn an_unpaintable_colour_is_transparent_rather_than_guessed() {
    // A token we cannot parse is a document we cannot paint yet. Inventing a
    // colour would be making a design decision for the user.
    let mut editor = Editor::new(1);
    editor
        .run(theme::create(&[(
            Namespace::Color,
            "page",
            "oklch(0.7 0.1 250)",
        )]))
        .expect("a theme");
    let node = add(&mut editor, ROOT, "bg-page");
    assert_eq!(
        paint::fill(&editor, node, Active::light(), &theme::of(&editor)),
        paint::NONE
    );
}

/// Renaming a token follows every class that references it.
///
/// The first version moved only the theme entry, and the panel proved it in
/// one try: renaming `page` left a frame filled with `bg-page`, a name the
/// theme no longer defined, and the fill vanished.
#[test]
fn renaming_a_token_rewrites_its_usages() {
    let mut editor = seeded();
    let node = add(&mut editor, ROOT, "bg-page hover:bg-page text-ink");
    let other = add(&mut editor, ROOT, "bg-brand");

    for command in
        theme::rename(&editor, Namespace::Color, "page", "canvas").expect("rename commands")
    {
        editor.run(command).expect("rename");
    }

    assert_eq!(
        editor.document().get(node, CLASS),
        Some("bg-canvas hover:bg-canvas text-ink"),
        "every reference follows, variants included",
    );
    assert_eq!(
        editor.document().get(other, CLASS),
        Some("bg-brand"),
        "a class on another token does not move",
    );
    let after = theme::of(&editor);
    assert_eq!(after.get(Namespace::Color, "canvas"), Some("#FFFFFF"));
    assert!(after.get(Namespace::Color, "page").is_none());
}

/// A token whose name is a suffix of another's must not capture it.
///
/// `bg-page` ends with `-age`, and a suffix match would rewrite it when the
/// `age` token renames. The reference check resolves the utility through the
/// stem table instead, so only a whole token after a real stem counts.
#[test]
fn renaming_a_token_is_not_a_suffix_match() {
    let mut editor = Editor::new(1);
    editor
        .run(theme::create(&[
            (Namespace::Color, "page", "#FFFFFF"),
            (Namespace::Color, "age", "#FF0000"),
        ]))
        .expect("a theme");
    let node = add(&mut editor, ROOT, "bg-page");

    for command in
        theme::rename(&editor, Namespace::Color, "age", "years").expect("rename commands")
    {
        editor.run(command).expect("rename");
    }

    assert_eq!(
        editor.document().get(node, CLASS),
        Some("bg-page"),
        "bg-page references page, not age",
    );
}

/// A component's `cva()` source follows a rename too.
///
/// The seed's Button reaches `brand` only through its table; a rename that
/// skipped sources would leave every instance resolving a dead token.
#[test]
fn renaming_a_token_rewrites_component_sources() {
    let mut editor = seeded();
    editor
        .run(client::component::declare(
            "Button",
            "<button className=\"bg-brand text-page\">Go</button>",
        ))
        .expect("a component");

    for command in
        theme::rename(&editor, Namespace::Color, "brand", "accent").expect("rename commands")
    {
        editor.run(command).expect("rename");
    }

    let source = client::component::source_of(&editor, ROOT, "Button");
    assert!(
        source.contains("bg-accent") && !source.contains("bg-brand"),
        "the source follows: {source}",
    );
    assert!(
        source.contains("text-page"),
        "other tokens in the source stay: {source}",
    );
}

/// A top-level frame is its own viewport (D-35): its width decides which
/// breakpoint variants are in force for everything inside it.
#[test]
fn a_frame_is_its_own_viewport() {
    use doc::resolve::Breakpoint;
    let mut editor = seeded();
    let desktop = add(&mut editor, ROOT, "flex w-[1440px] h-[400px] bg-page");
    let wide_child = add(&mut editor, desktop, "w-4 h-4 bg-page md:bg-brand");
    let mobile = add(&mut editor, ROOT, "flex w-[390px] h-[400px] bg-page");
    let narrow_child = add(&mut editor, mobile, "w-4 h-4 bg-page md:bg-brand");
    let theme = theme::of(&editor);

    let rects = solve(&editor, ROOT, Space::Content, Active::light(), &theme);
    let active_of = |node| {
        rects
            .iter()
            .find(|r| r.node == node)
            .expect("solved")
            .active
    };
    assert_eq!(active_of(wide_child).breakpoint, Breakpoint::Lg);
    assert_eq!(active_of(narrow_child).breakpoint, Breakpoint::Base);

    // And the paint follows: the same class string, two different fills,
    // because the two frames are two different viewports.
    let library = doc::jsx::Library::new();
    let wide_fill = paint::fill_with(&editor, wide_child, active_of(wide_child), &library, &theme);
    let narrow_fill = paint::fill_with(
        &editor,
        narrow_child,
        active_of(narrow_child),
        &library,
        &theme,
    );
    assert_ne!(
        wide_fill, narrow_fill,
        "md:bg-brand applies at 1440 and not at 390",
    );
}
