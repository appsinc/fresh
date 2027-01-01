//! Multi-select property editing, per control family (0046, parity §7).
//!
//! The shape every test keeps: two nodes selected, one write, both carry the
//! class, one undo restores both, and the reader shows the mixed state while
//! the nodes still disagree.

use crate::State;

/// A file with two sibling frames on the page, both selected, a as key.
fn two_selected() -> (State, crdt::NodeId, crdt::NodeId) {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(600.0, 400.0);
    let a = s.doc.editor.selection().key().expect("first frame");
    s.insert_frame(300.0, 200.0);
    let b = s.doc.editor.selection().key().expect("second frame");
    s.doc.editor.selection_mut().set([a, b]);
    (s, a, b)
}

fn class_of(s: &State, node: crdt::NodeId) -> String {
    s.doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default()
        .to_owned()
}

/// The layout family: an exact field write lands on both nodes, one undo
/// restores both, and the whole gesture is a single history step.
#[test]
fn a_field_write_lands_on_every_selected_node_and_undoes_once() {
    let (mut s, a, b) = two_selected();
    let before_a = class_of(&s, a);
    let before_b = class_of(&s, b);
    let depth = s.doc.editor.history().undo_depth();

    s.set_field_to(crate::inspector::Field::Gap, 16.0);
    assert!(
        class_of(&s, a).contains("gap-[16px]"),
        "{}",
        class_of(&s, a)
    );
    assert!(
        class_of(&s, b).contains("gap-[16px]"),
        "{}",
        class_of(&s, b)
    );
    assert_eq!(
        s.doc.editor.history().undo_depth(),
        depth + 1,
        "one gesture, one step",
    );

    s.undo();
    assert_eq!(class_of(&s, a), before_a, "undo restored the key node");
    assert_eq!(class_of(&s, b), before_b, "and the other node with it");
}

/// A stepper moves each node one notch from its own value, so a mixed
/// selection stays mixed instead of levelling.
#[test]
fn a_step_moves_each_node_from_its_own_value() {
    let (mut s, a, b) = two_selected();
    s.doc.editor.selection_mut().select(a);
    s.set_field_to(crate::inspector::Field::Gap, 8.0);
    s.doc.editor.selection_mut().select(b);
    s.set_field_to(crate::inspector::Field::Gap, 16.0);
    s.doc.editor.selection_mut().set([a, b]);

    s.step_layout(crate::inspector::Field::Gap, true);
    assert!(
        class_of(&s, a).contains("gap-[12px]"),
        "8+4: {}",
        class_of(&s, a)
    );
    assert!(
        class_of(&s, b).contains("gap-[20px]"),
        "16+4: {}",
        class_of(&s, b)
    );
}

/// The paint family, through the picker: a fill token lands on both and one
/// undo restores both.
#[test]
fn a_fill_token_lands_on_every_selected_node() {
    let (mut s, a, b) = two_selected();
    let before_b = class_of(&s, b);

    s.set_fill_token("accent");
    assert!(class_of(&s, a).contains("bg-accent"), "{}", class_of(&s, a));
    assert!(class_of(&s, b).contains("bg-accent"), "{}", class_of(&s, b));

    s.undo();
    assert_eq!(class_of(&s, b), before_b, "one undo reached both");
}

/// The effects family: a shadow lands on both; the stroke style keyword
/// replaces on both; and removing strips both.
#[test]
fn effects_and_stroke_style_write_through_the_selection() {
    let (mut s, a, b) = two_selected();

    s.add_shadow(false);
    assert!(class_of(&s, a).contains("shadow-md"));
    assert!(class_of(&s, b).contains("shadow-md"));

    s.set_stroke_style("dashed");
    assert!(class_of(&s, a).contains("border-dashed"));
    assert!(class_of(&s, b).contains("border-dashed"));

    s.remove_shadow(false);
    assert!(!class_of(&s, a).contains("shadow-md"));
    assert!(!class_of(&s, b).contains("shadow-md"));
}

/// The typography family: `set_type` reaches every selected text node.
#[test]
fn set_type_lands_on_every_selected_node() {
    let (mut s, a, b) = two_selected();
    s.set_type("text-2xl");
    assert!(class_of(&s, a).contains("text-2xl"));
    assert!(class_of(&s, b).contains("text-2xl"));

    s.undo();
    assert!(!class_of(&s, a).contains("text-2xl"));
    assert!(!class_of(&s, b).contains("text-2xl"));
}

/// The flip toggle is a write-through: the key object decides the direction
/// and a disagreeing selection comes out agreeing with it.
#[test]
fn toggle_flip_writes_through_a_mixed_selection() {
    let (mut s, a, b) = two_selected();
    // b flipped, a not: the selection disagrees.
    s.doc.editor.selection_mut().select(b);
    s.toggle_flip(true);
    assert!(class_of(&s, b).contains("-scale-x-100"));
    s.doc.editor.selection_mut().set([a, b]);

    // Key (a) is unflipped, so the press flips everything on.
    s.toggle_flip(true);
    assert!(class_of(&s, a).contains("-scale-x-100"));
    assert!(class_of(&s, b).contains("-scale-x-100"));

    // And now the key is flipped, so the press clears everything.
    s.toggle_flip(true);
    assert!(!class_of(&s, a).contains("-scale-x-100"));
    assert!(!class_of(&s, b).contains("-scale-x-100"));
}

/// The mixed reader: nodes that disagree about a field answer mixed, nodes
/// that agree do not, and a write-through replaces the disagreement.
#[test]
fn a_disagreeing_selection_reads_mixed_until_a_write_levels_it() {
    let (mut s, a, b) = two_selected();
    s.doc.editor.selection_mut().select(a);
    s.set_field_to(crate::inspector::Field::Gap, 8.0);
    s.doc.editor.selection_mut().select(b);
    s.set_field_to(crate::inspector::Field::Gap, 16.0);
    s.doc.editor.selection_mut().set([a, b]);

    assert!(crate::batch::mixed(
        &s.doc.editor,
        crate::inspector::Field::Gap
    ));
    assert!(
        !crate::batch::mixed(&s.doc.editor, crate::inspector::Field::Opacity),
        "both are fully opaque, so opacity agrees",
    );

    s.set_field_to(crate::inspector::Field::Gap, 24.0);
    assert!(
        !crate::batch::mixed(&s.doc.editor, crate::inspector::Field::Gap),
        "a write-through levels the disagreement",
    );
}

/// The inspector draws the word Mixed over a disagreeing selection, in the
/// idiom the stroke width row set.
#[test]
fn the_gap_field_draws_mixed_over_a_disagreeing_selection() {
    fn texts(e: &rune::El, out: &mut Vec<String>) {
        if let Some(spec) = &e.text {
            out.push(spec.content.to_string());
        }
        for child in &e.children {
            texts(child, out);
        }
    }
    let (mut s, a, b) = two_selected();
    s.doc.editor.selection_mut().select(a);
    s.set_field_to(crate::inspector::Field::Gap, 8.0);
    s.doc.editor.selection_mut().select(b);
    s.set_field_to(crate::inspector::Field::Gap, 16.0);
    s.doc.editor.selection_mut().set([a, b]);

    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    let mut words = Vec::new();
    texts(&view, &mut words);
    assert!(
        words.iter().any(|w| w == "Mixed"),
        "a disagreeing gap must read Mixed, got {words:?}",
    );
}

/// Copy properties takes the key object's paint, effects and typography;
/// paste lands them on every selected node, replaces what they had in
/// those families, leaves layout alone, and undoes as one step.
#[test]
fn copied_properties_paste_onto_the_whole_selection_and_undo_once() {
    let (mut s, a, b) = two_selected();
    // b carries its own look and its own layout.
    s.doc.editor.selection_mut().select(b);
    s.set_fill_token("ink");
    let b_class_before = class_of(&s, b);
    assert!(b_class_before.contains("bg-ink"));

    // Style the source by hand: paint, an effect, typography, and layout.
    s.doc.editor.selection_mut().select(a);
    s.set_fill_token("accent");
    s.add_shadow(false);
    s.set_type("text-2xl");

    // Copy from a, paste onto both.
    s.doc.editor.selection_mut().select(a);
    s.copy_properties();
    s.doc.editor.selection_mut().set([a, b]);
    s.paste_properties();

    for node in [a, b] {
        let class = class_of(&s, node);
        assert!(class.contains("bg-accent"), "{node}: {class}");
        assert!(class.contains("shadow-md"), "{node}: {class}");
        assert!(class.contains("text-2xl"), "{node}: {class}");
        assert!(!class.contains("bg-ink"), "paste replaces: {class}");
    }
    // Layout stayed: b keeps its own width, not a's.
    assert!(class_of(&s, b).contains("w-[300px]"), "{}", class_of(&s, b));
    assert!(class_of(&s, a).contains("w-[600px]"), "{}", class_of(&s, a));

    // One undo restores both targets together.
    s.undo();
    assert_eq!(class_of(&s, b), b_class_before, "b came back whole");
    assert!(class_of(&s, a).contains("bg-accent"), "a kept its own look");
}

/// Select same, from the canvas: the menu entry replaces the selection with
/// every node on the page sharing the key object's trait, and a criterion
/// nothing matches leaves the selection alone.
#[test]
fn select_same_replaces_the_selection_with_every_match() {
    let (mut s, a, b) = two_selected();
    // Give both the same fill, and only a a name of its own.
    s.set_fill_token("accent");
    s.doc.editor.selection_mut().select(a);

    s.select_same(client::select_same::Criterion::Fill);
    assert_eq!(
        s.doc.editor.selection().nodes(),
        [a, b],
        "both frames carry bg-accent",
    );

    // A frame has no font, and an empty answer must not eat the selection.
    s.doc.editor.selection_mut().select(a);
    s.select_same(client::select_same::Criterion::Font);
    assert_eq!(s.doc.editor.selection().nodes(), [a], "selection survives");

    // Same name matches only the exemplar: both are called Frame, so both.
    s.select_same(client::select_same::Criterion::Name);
    assert_eq!(s.doc.editor.selection().nodes(), [a, b], "both named Frame");
}

/// A multi-select scrub coalesces: a typed gap and three notches on two
/// nodes fold into one step, exactly as a single selection's run does, and
/// undoing it lands before the whole run started.
#[test]
fn a_multi_select_scrub_is_one_undo_step() {
    let (mut s, a, b) = two_selected();
    let depth = s.doc.editor.history().undo_depth();

    s.set_field_to(crate::inspector::Field::Gap, 8.0);
    s.step_layout(crate::inspector::Field::Gap, true);
    s.step_layout(crate::inspector::Field::Gap, true);
    s.step_layout(crate::inspector::Field::Gap, true);
    assert!(
        class_of(&s, a).contains("gap-[20px]"),
        "{}",
        class_of(&s, a)
    );
    assert_eq!(
        s.doc.editor.history().undo_depth(),
        depth + 1,
        "a scrub coalesces into one step",
    );

    s.undo();
    assert!(!class_of(&s, a).contains("gap-"), "{}", class_of(&s, a));
    assert!(!class_of(&s, b).contains("gap-"), "{}", class_of(&s, b));
}
