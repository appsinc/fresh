//! Typography (D-30): each control writes one utility, and the merges keep
//! the others.

use super::*;

/// A text node selected, in a live editor.
fn text_fixture() -> (State, crdt::NodeId) {
    let mut s = crate::live::fixture::empty_file();
    s.insert_frame(600.0, 400.0);
    s.choose_tool(crate::tools::Tool::Text);
    s.insert_here();
    let node = s.doc.editor.selection().key().expect("a text layer");
    (s, node)
}

fn class_of(s: &State, node: crdt::NodeId) -> String {
    s.doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default()
        .to_owned()
}

/// Size, weight, family and alignment coexist in one class string.
///
/// **The merge is the test.** `text-` and `font-` are several properties
/// wearing one stem, and before `group_of_with` split them by what the value
/// resolves to, writing `text-center` deleted the node's size and colour.
#[test]
fn the_four_writes_coexist() {
    let (mut s, node) = text_fixture();
    s.set_type("text-xl");
    s.set_type("font-semibold");
    s.set_type("font-mono");
    s.set_type("text-center");

    let class = class_of(&s, node);
    for expected in ["text-xl", "font-semibold", "font-mono", "text-center"] {
        assert!(class.contains(expected), "`{expected}` survived: {class}");
    }

    // And like replaces like.
    s.set_type("text-sm");
    s.set_type("font-medium");
    let class = class_of(&s, node);
    assert!(
        class.contains("text-sm") && !class.contains("text-xl"),
        "{class}"
    );
    assert!(
        class.contains("font-medium") && !class.contains("font-semibold"),
        "{class}",
    );
    assert!(class.contains("font-mono"), "the family stayed: {class}");
}

/// What was written is what the canvas will draw: the resolved run moves.
#[test]
fn the_resolved_run_follows_the_writes() {
    let (mut s, _) = text_fixture();
    let before = s.selected_text_run().expect("a run");
    assert_eq!(before.size, 16.0, "the default");

    s.set_type("text-2xl");
    s.set_type("font-mono");
    s.set_type("text-right");
    let run = s.selected_text_run().expect("a run");
    assert_eq!(run.size, 24.0, "the theme's --text-2xl");
    assert_eq!(run.face, typeset::Face::Mono);
    assert_eq!(run.align, client::layout::TextAlign::Right);
}

/// The size comes from the document's theme, not a table of Tailwind's.
#[test]
fn the_scale_is_the_documents_own() {
    let (mut s, _) = text_fixture();
    s.set_type("text-xl");
    assert_eq!(s.selected_text_run().expect("a run").size, 20.0);

    // Retype the token, the way the Theme panel does.
    s.set_token_value_ns(doc::theme::Namespace::Text, "xl", "28px");
    assert_eq!(
        s.selected_text_run().expect("a run").size,
        28.0,
        "the canvas follows the theme, not a hardcoded scale",
    );
}

/// One typography write is one undo step.
#[test]
fn a_type_write_is_one_undo() {
    let (mut s, node) = text_fixture();
    let before = class_of(&s, node);
    s.set_type("text-4xl");
    assert_ne!(class_of(&s, node), before);
    s.undo();
    assert_eq!(class_of(&s, node), before);
}

/// Leading and tracking are live fields: the stepper path writes the class,
/// the run reads it back, and tracking may go negative.
#[test]
fn leading_and_tracking_fields_write_and_read_back() {
    use crate::inspector::Field;
    let (mut s, node) = text_fixture();

    s.set_field_to(Field::Leading, 28.0);
    assert!(class_of(&s, node).contains("leading-[28px]"));
    assert_eq!(s.selected_text_run().expect("a run").leading, Some(28.0));

    // One notch down from zero tracking is half a pixel the other way.
    s.step_layout(Field::Tracking, false);
    assert!(
        class_of(&s, node).contains("tracking-[-0.5px]"),
        "{}",
        class_of(&s, node),
    );
    assert_eq!(s.selected_text_run().expect("a run").tracking, -0.5);

    // Typing zero is CSS normal: the family goes, never a tracking-0.
    s.set_field_to(Field::Tracking, 0.0);
    assert!(!class_of(&s, node).contains("tracking"));

    // The appended fields read what they wrote, for the scrub's base.
    assert_eq!(Field::Leading.read(&s.doc.editor, node), Some(28.0));
    assert_eq!(Field::Tracking.read(&s.doc.editor, node), Some(0.0));
}

/// The resize dropdown writes the documented model (0044) exactly: the
/// classes per mode, and nothing stale left behind on a switch.
#[test]
fn the_resize_dropdown_writes_the_documented_model() {
    let (mut s, node) = text_fixture();

    s.choose_text_resize("fixed");
    let class = class_of(&s, node);
    assert!(class.contains("w-"), "{class}");
    assert!(class.contains("h-"), "{class}");
    assert!(!class.contains("whitespace"), "{class}");

    s.choose_text_resize("auto-h");
    let class = class_of(&s, node);
    assert!(class.contains("w-"), "{class}");
    assert!(!class.contains("h-["), "{class}");
    assert!(!class.contains("whitespace"), "wrap is what a width means");

    s.choose_text_resize("auto-w");
    let class = class_of(&s, node);
    assert!(class.contains("whitespace-nowrap"), "{class}");
    assert!(!class.contains("w-"), "{class}");
    assert!(!class.contains("h-"), "{class}");
    assert!(!s.selected_text_run().expect("a run").wrap);
}

/// Truncate and line-clamp retire each other through the dropdown.
#[test]
fn truncate_picks_replace_each_other() {
    let (mut s, node) = text_fixture();

    s.choose_truncate("truncate");
    assert!(class_of(&s, node).contains("truncate"));
    assert_eq!(s.selected_text_run().expect("a run").clamp, Some(1));

    s.choose_truncate("clamp-2");
    let class = class_of(&s, node);
    assert!(class.contains("line-clamp-2"), "{class}");
    assert!(!class.contains("truncate"), "{class}");
    assert_eq!(s.selected_text_run().expect("a run").clamp, Some(2));

    s.choose_truncate("none");
    let class = class_of(&s, node);
    assert!(!class.contains("line-clamp"), "{class}");
    assert_eq!(s.selected_text_run().expect("a run").clamp, None);
}

/// The figures picker holds one keyword at a time, and Default is the
/// absence of all four.
#[test]
fn figure_picks_replace_and_default_clears() {
    let (mut s, node) = text_fixture();
    s.choose_figures("tabular-nums");
    assert!(class_of(&s, node).contains("tabular-nums"));
    assert!(s.selected_text_run().expect("a run").figures.tabular);

    s.choose_figures("oldstyle-nums");
    let class = class_of(&s, node);
    assert!(class.contains("oldstyle-nums"), "{class}");
    assert!(!class.contains("tabular-nums"), "{class}");

    s.choose_figures("default");
    assert!(!class_of(&s, node).contains("nums"));
}

/// A named style is the `--text-*` token plus its same-named companions,
/// where the theme defines them. The tokens are the styles (0036).
#[test]
fn a_named_style_applies_its_companion_tokens() {
    let (mut s, node) = text_fixture();
    // Plain: only the size token exists under this name.
    s.apply_text_style("xl");
    let class = class_of(&s, node);
    assert!(class.contains("text-xl"), "{class}");
    assert!(!class.contains("leading-xl"), "{class}");

    // Give the theme a leading under the same name; the style now pairs it.
    s.set_token_value_ns(doc::theme::Namespace::Leading, "xl", "28px");
    s.apply_text_style("xl");
    let class = class_of(&s, node);
    assert!(class.contains("leading-xl"), "{class}");
    let run = s.selected_text_run().expect("a run");
    assert_eq!(run.size, 20.0);
    assert_eq!(run.leading, Some(28.0));

    // Detach is just editing a field afterwards.
    s.set_field_to(crate::inspector::Field::Leading, 30.0);
    assert!(class_of(&s, node).contains("leading-[30px]"));
}

/// The section mounts every row where a pointer can reach it, and the
/// drill-in's rows exactly when it is open.
#[test]
fn the_typography_section_mounts_its_rows() {
    fn count(e: &rune::El, key: &str) -> usize {
        usize::from(e.key.as_deref() == Some(key))
            + e.children
                .iter()
                .map(|child| count(child, key))
                .sum::<usize>()
    }
    let (mut s, _) = text_fixture();
    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    for key in [
        "ty-style",
        "ty-family",
        "ty-ws",
        "ty-lt",
        "ty-pi",
        "ty-align",
        "ty-fit",
        "ty-ink",
        "ty-more",
    ] {
        assert_eq!(count(&view, key), 1, "{key} is mounted exactly once");
    }
    assert_eq!(count(&view, "ty-case"), 0, "the drill-in starts closed");

    s.type_details = true;
    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    for key in ["ty-case", "ty-list", "ty-deco"] {
        assert_eq!(count(&view, key), 1, "{key} is mounted exactly once");
    }
}

/// The List cells (0045): Bulleted and Numbered replace each other and keep
/// the position class beside them; None strips the whole family; the run
/// reads back exactly what the control wrote.
#[test]
fn the_list_control_writes_and_clears_the_family() {
    use typeset::list::Marker;
    let (mut s, node) = text_fixture();

    s.choose_list("disc");
    assert!(class_of(&s, node).contains("list-disc"));
    let run = s.selected_text_run().expect("a run");
    assert_eq!(run.list.marker, Marker::Disc);
    assert!(!run.list.inside, "outside is the default");

    s.set_type("list-inside");
    s.choose_list("decimal");
    let class = class_of(&s, node);
    assert!(class.contains("list-decimal"), "{class}");
    assert!(
        !class.contains("list-disc"),
        "the markers are a conflict group: {class}",
    );
    assert!(
        class.contains("list-inside"),
        "switching the marker keeps the position: {class}",
    );
    let run = s.selected_text_run().expect("a run");
    assert_eq!(run.list.marker, Marker::Decimal);
    assert!(run.list.inside);

    s.choose_list("none");
    let class = class_of(&s, node);
    assert!(!class.contains("list-"), "None is absence: {class}");
    assert_eq!(
        s.selected_text_run().expect("a run").list,
        typeset::list::List::NONE,
    );
}

/// A family this build cannot draw shows the fallback and says so, in the
/// dropdown row and under it, never silently.
#[test]
fn a_missing_family_is_marked_never_silent() {
    fn count(e: &rune::El, key: &str) -> usize {
        usize::from(e.key.as_deref() == Some(key))
            + e.children
                .iter()
                .map(|child| count(child, key))
                .sum::<usize>()
    }
    let (mut s, _) = text_fixture();
    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    assert_eq!(
        count(&view, "ty-missing"),
        0,
        "known families carry no note"
    );

    s.set_token_value_ns(
        doc::theme::Namespace::Font,
        "sans",
        "\"Playfair Display\", serif",
    );
    s.set_type("font-sans");
    let run = s.selected_text_run().expect("a run");
    assert_eq!(run.missing.as_deref(), Some("Playfair Display"));
    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    assert_eq!(count(&view, "ty-missing"), 1, "the note is mounted");
    assert_eq!(count(&view, "ty-family-warn"), 1, "the dropdown is marked");
}
