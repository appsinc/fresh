//! Variants, swaps, and the overrides that have to survive both.
//!
//! `0010-roadmap.md`: *"override preservation across swaps is deceptively hard
//! and is exactly where competitors lose designers' trust."* The answer in
//! `0038-variants-and-components.md` is a storage decision — an instance's
//! `class` holds overrides and nothing else — so most of these assert that
//! nothing on the write path can bake a resolved class in, which is stronger
//! than asserting the overrides happened to survive.

use client::layout::CLASS;
use client::{Command, Editor, Place, ROOT, component};
use crdt::{NodeId, Op};
use doc::resolve::Active;
use doc::theme::Theme;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const BUTTON: &str = r#"export const props = {
  variant: { type: "variant", values: ["primary", "ghost"], default: "primary" },
  size: { type: "variant", values: ["sm", "md"], default: "md" },
};

const button = cva("inline-flex items-center rounded", {
  variants: {
    variant: { primary: "bg-brand text-page", ghost: "bg-page text-ink" },
    size: { sm: "h-8 px-3", md: "h-10 px-4" },
  },
  defaultVariants: { variant: "primary", size: "md" },
});

export default function Button({ variant, size }) {
  return <div className={button({ variant, size })} />;
}
"#;

const BADGE: &str = r#"export const props = {
  tone: { type: "variant", values: ["info", "warn"], default: "info" },
};

const badge = cva("inline-flex rounded-full", {
  variants: { tone: { info: "bg-brand", warn: "bg-ink" } },
  defaultVariants: { tone: "info" },
});

export default function Badge({ tone }) {
  return <div className={badge({ tone })} />;
}
"#;

fn theme() -> Theme {
    Theme::parse(
        r"
@theme {
  --color-brand: #2563EB;
  --color-page: #FFFFFF;
  --color-ink: #18181B;
  --spacing-3: 12px;
  --spacing-4: 16px;
  --spacing-8: 32px;
  --spacing-10: 40px;
  --radius-full: 9999px;
}
",
    )
}

fn seeded() -> Editor {
    let mut editor = Editor::new(1);
    editor
        .run(component::declare("Button", BUTTON))
        .expect("Button");
    editor
        .run(component::declare("Badge", BADGE))
        .expect("Badge");
    editor
}

/// An instance of `component`, carrying `overrides` as its own class.
fn instance(editor: &mut Editor, component: &str, overrides: &str) -> NodeId {
    editor
        .run(Command::Insert {
            parent: ROOT,
            place: Place::Last,
            props: vec![
                (client::tree::TAG.to_string(), component.to_string()),
                (CLASS.to_string(), overrides.to_string()),
            ],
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

fn classes(editor: &Editor, node: NodeId) -> String {
    component::classes(editor, node, &component::library(editor), &theme())
}

#[test]
fn a_component_definition_is_not_a_layer() {
    let mut editor = seeded();
    instance(&mut editor, "Button", "");
    assert_eq!(component::nodes(&editor).len(), 2, "two definitions");
    assert_eq!(client::tree::rows(&editor).len(), 1, "one layer");
}

#[test]
fn an_instance_renders_its_components_default_variant() {
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "");
    let text = classes(&editor, node);
    assert!(text.contains("bg-brand"), "the default variant: {text}");
    assert!(text.contains("h-10"), "the default size: {text}");
    assert!(text.contains("rounded"), "and the base: {text}");
}

#[test]
fn selecting_a_variant_changes_what_renders() {
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "");
    let library = component::library(&editor);
    let command =
        component::set_variant(&editor, node, &library, "variant", "ghost").expect("a variant");
    editor.run(command).expect("set");

    let text = classes(&editor, node);
    assert!(text.contains("bg-page"), "{text}");
    assert!(
        !text.contains("bg-brand"),
        "the old variant is gone: {text}"
    );
}

#[test]
fn an_override_survives_a_variant_change() {
    // The sentence the roadmap cares about.
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "rounded-full");
    assert!(classes(&editor, node).contains("rounded-full"));

    let library = component::library(&editor);
    let command =
        component::set_variant(&editor, node, &library, "variant", "ghost").expect("a variant");
    editor.run(command).expect("set");

    let text = classes(&editor, node);
    assert!(
        text.contains("rounded-full"),
        "the override survived: {text}"
    );
    assert!(text.contains("bg-page"), "and the variant applied: {text}");
}

#[test]
fn an_override_wins_over_the_variant_it_conflicts_with() {
    // Not merely "both present" — the instance has to *beat* the component on a
    // shared conflict group, which is what an override means.
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "bg-ink");
    let text = classes(&editor, node);
    assert!(text.contains("bg-ink"), "{text}");
    assert!(!text.contains("bg-brand"), "the instance wins: {text}");
}

#[test]
fn no_write_path_can_bake_a_resolved_class_into_an_instance() {
    // The real property. Overrides survive *because* the resolved classes are
    // never stored, so this asserts the storage rather than the symptom.
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "rounded-full");
    let library = component::library(&editor);

    for (axis, value) in [("variant", "ghost"), ("size", "sm"), ("variant", "primary")] {
        let command = component::set_variant(&editor, node, &library, axis, value).expect("axis");
        editor.run(command).expect("set");
        assert_eq!(
            editor.document().get(node, CLASS),
            Some("rounded-full"),
            "the stored class must stay the override alone, after {axis}={value}"
        );
    }
    let swap = component::swap(&editor, node, "Badge").expect("a swap");
    editor.run(swap).expect("swap");
    assert_eq!(editor.document().get(node, CLASS), Some("rounded-full"));
}

#[test]
fn a_swap_keeps_the_override() {
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "rounded-full");
    let swap = component::swap(&editor, node, "Badge").expect("a swap");
    editor.run(swap).expect("swap");

    let text = classes(&editor, node);
    assert!(
        text.contains("rounded-full"),
        "the override survived: {text}"
    );
    assert!(
        text.contains("bg-brand"),
        "Badge's default tone applied: {text}"
    );
}

#[test]
fn a_swap_keeps_a_selection_the_new_component_does_not_declare() {
    // Deleting it would make a swap lossy in a way a designer cannot see until
    // they swap back — the exact shape of losing their trust.
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "");
    let library = component::library(&editor);
    let command =
        component::set_variant(&editor, node, &library, "variant", "ghost").expect("a variant");
    editor.run(command).expect("set");

    editor
        .run(component::swap(&editor, node, "Badge").expect("a swap"))
        .expect("swap");
    assert_eq!(
        editor.document().get(node, "prop:variant"),
        Some("ghost"),
        "the selection is kept while it is unused"
    );
    // Badge has no `variant` axis, so it renders on its own default and does
    // not try to apply a value it does not know.
    let text = classes(&editor, node);
    assert!(text.contains("bg-brand"), "Badge's default tone: {text}");
    assert!(!text.contains("bg-page"), "and not Button's ghost: {text}");

    editor
        .run(component::swap(&editor, node, "Button").expect("a swap"))
        .expect("swap back");
    assert!(
        classes(&editor, node).contains("bg-page"),
        "swapping back restores the selection"
    );
}

#[test]
fn every_step_is_undoable() {
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "rounded-full");
    let before = classes(&editor, node);
    let library = component::library(&editor);

    editor
        .run(
            component::set_variant(&editor, node, &library, "variant", "ghost").expect("a variant"),
        )
        .expect("set");
    editor
        .run(component::swap(&editor, node, "Badge").expect("a swap"))
        .expect("swap");

    editor.undo().expect("undo the swap");
    editor.undo().expect("undo the variant");
    assert_eq!(classes(&editor, node), before);
}

#[test]
fn the_axes_come_from_the_component_in_declaration_order() {
    // Declaration order, not name order: `Props` keeps what the component was
    // written in, and that is what a designer expects to read.
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "");
    let library = component::library(&editor);
    let tree = component::component_of(&editor, node, &library).expect("a component");
    let axes = component::axes(&editor, node, tree);

    assert_eq!(
        axes.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
        ["variant", "size"]
    );
    assert_eq!(axes[0].values, ["primary", "ghost"]);
    assert_eq!(axes[0].selected, "primary", "the component's default");
}

#[test]
fn the_axes_show_what_this_instance_selected() {
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "");
    let library = component::library(&editor);
    editor
        .run(component::set_variant(&editor, node, &library, "size", "sm").expect("an axis"))
        .expect("set");

    let tree = component::component_of(&editor, node, &library).expect("a component");
    let axes = component::axes(&editor, node, tree);
    assert_eq!(axes[1].selected, "sm");
    assert_eq!(axes[0].selected, "primary", "the other axis is untouched");
}

#[test]
fn a_value_the_component_does_not_declare_is_refused() {
    // So the control cannot write a prop nothing reads.
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "");
    let library = component::library(&editor);
    assert!(component::set_variant(&editor, node, &library, "variant", "loud").is_none());
    assert!(component::set_variant(&editor, node, &library, "tone", "info").is_none());
}

#[test]
fn an_instance_of_a_component_that_does_not_exist_keeps_its_own_classes() {
    // A swap can name a component that is not there, and a document that
    // refused to render because one instance is wrong is one a designer
    // cannot fix.
    let mut editor = seeded();
    let node = instance(&mut editor, "Missing", "bg-brand p-4");
    assert_eq!(classes(&editor, node), "p-4 bg-brand");
}

#[test]
fn a_component_that_does_not_parse_is_simply_absent() {
    let mut editor = seeded();
    editor
        .run(component::declare(
            "Broken",
            "export default function Broken() { return 1 + 1 }",
        ))
        .expect("declare");
    let library = component::library(&editor);
    assert!(library.get("Broken").is_none());
    assert!(library.get("Button").is_some(), "and the others still load");
}

#[test]
fn a_variant_edit_is_a_set_and_a_swap_is_a_set() {
    // The four ops stay four (D-035). Components are not a new kind of edit.
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "");
    let library = component::library(&editor);
    match component::set_variant(&editor, node, &library, "variant", "ghost").expect("a variant") {
        Command::Set { key, .. } => assert_eq!(key, "prop:variant"),
        other => panic!("expected a Set: {other:?}"),
    }
    match component::swap(&editor, node, "Badge").expect("a swap") {
        Command::Set { key, .. } => assert_eq!(key, client::tree::TAG),
        other => panic!("expected a Set: {other:?}"),
    }
}

#[test]
fn an_instance_lays_out_and_paints_from_its_variant() {
    // The canvas end: a variant change has to reach the rectangles and the
    // pixels, not only the class string.
    let mut editor = seeded();
    let node = instance(&mut editor, "Button", "");
    let library = component::library(&editor);
    let theme = theme();

    let rects = |editor: &Editor| {
        client::layout::solve_with(
            editor,
            node,
            client::layout::Space::Content,
            Active::light(),
            &component::library(editor),
            &theme,
        )[0]
    };
    let before = rects(&editor);
    let fill_before = client::paint::fill_with(&editor, node, Active::light(), &library, &theme);

    editor
        .run(component::set_variant(&editor, node, &library, "size", "sm").expect("an axis"))
        .expect("set");
    editor
        .run(
            component::set_variant(&editor, node, &library, "variant", "ghost").expect("a variant"),
        )
        .expect("set");

    let after = rects(&editor);
    let fill_after = client::paint::fill_with(
        &editor,
        node,
        Active::light(),
        &component::library(&editor),
        &theme,
    );

    assert_ne!(before.h, after.h, "h-10 became h-8");
    assert_ne!(fill_before, fill_after, "bg-brand became bg-page");
}
