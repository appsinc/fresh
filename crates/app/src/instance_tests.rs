//! Instances: variant picks, refusals, and resetting overrides.
//!
//! Split from `live_tests.rs` at the 800-line cap.

use super::*;

/// A menu pick and a keystroke write the same variant, through one function.
///
/// **D-33: a dropdown, not a cycle.** The dropdown resolves to
/// `set_variant(axis, value)`; `[`/`]` cycle to the neighbouring value and
/// call the same thing, so the two paths cannot drift.
#[test]
fn a_variant_pick_is_the_same_write_as_a_cycle() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("the seed's instance");
    let library = client::component::library(&s.doc.editor);
    let tree = client::component::component_of(&s.doc.editor, node, &library).expect("an instance");
    let axes = client::component::axes(&s.doc.editor, node, tree);
    let axis = axes.first().expect("a variant axis");
    let other = axis
        .values
        .iter()
        .find(|v| **v != axis.selected)
        .expect("a second value")
        .clone();
    let name = axis.name.clone();
    drop(library);

    s.set_variant(&name, &other);
    let library = client::component::library(&s.doc.editor);
    let tree =
        client::component::component_of(&s.doc.editor, node, &library).expect("still an instance");
    let after = client::component::axes(&s.doc.editor, node, tree);
    assert_eq!(
        after
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.selected.clone()),
        Some(other),
        "the pick landed",
    );
}

/// Picking a value the component does not declare writes nothing.
#[test]
fn an_unknown_variant_value_is_refused() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("an instance");
    let before = s.doc.editor.document().properties(node);
    s.set_variant("variant", "nonsense");
    assert_eq!(s.doc.editor.document().properties(node), before);
}

/// Reset overrides clears the class and keeps the variant choice.
///
/// **Figma's rule**: resetting overrides does not change which variant you
/// picked, because the variant is a property and the override is the class.
#[test]
fn reset_overrides_keeps_the_variant() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("the seed's instance");

    // An override, and a non-default variant.
    s.doc
        .run(client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value: "bg-brand".to_owned(),
        })
        .expect("an override");
    let library = client::component::library(&s.doc.editor);
    let tree = client::component::component_of(&s.doc.editor, node, &library).expect("an instance");
    let axis = client::component::axes(&s.doc.editor, node, tree)
        .into_iter()
        .next()
        .expect("an axis");
    let other = axis
        .values
        .iter()
        .find(|v| **v != axis.selected)
        .expect("another value")
        .clone();
    drop(library);
    s.set_variant(&axis.name, &other);

    s.reset_overrides();
    assert_eq!(
        client::component::overrides(&s.doc.editor, node),
        "",
        "the class override is gone",
    );
    let library = client::component::library(&s.doc.editor);
    let tree = client::component::component_of(&s.doc.editor, node, &library).expect("an instance");
    let after = client::component::axes(&s.doc.editor, node, tree);
    assert_eq!(
        after
            .iter()
            .find(|a| a.name == axis.name)
            .map(|a| a.selected.clone()),
        Some(other),
        "and the variant choice survived",
    );

    // One undo puts the override back.
    s.undo();
    assert_eq!(
        client::component::overrides(&s.doc.editor, node),
        "bg-brand"
    );
}
