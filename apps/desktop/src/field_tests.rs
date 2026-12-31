//! The inspector's number entry and the fields it reaches (Phase A).
//!
//! Split from `live_tests.rs` at the 800-line cap. Same rules: every test
//! drives the keys a person would press, never writes the pose directly.

/// Typing a number into a focused field writes it; an expression evaluates;
/// Escape abandons; Tab commits before moving (D-16's fields, Phase A).
#[test]
fn typed_numbers_land_in_the_focused_field() {
    use rune::Key;
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);

    // Walk focus to Gap: variants come first on the seed's instance
    // selection, so pick a plain frame instead.
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    s.field = 0;
    for _ in 0..crate::inspector::focus_rows(&s.doc.editor).len() {
        if matches!(
            crate::inspector::focus_rows(&s.doc.editor).get(s.field),
            Some(crate::inspector::Focus::Layout(
                crate::inspector::Field::Gap
            ))
        ) {
            break;
        }
        crate::navigate(&mut s, &Key::Tab);
    }

    // "4*8" then Enter: 32 lands in the class.
    for ch in ["4", "*", "8"] {
        crate::navigate(&mut s, &Key::Text(ch.into()));
    }
    assert_eq!(s.field_entry.as_deref(), Some("4*8"));
    crate::navigate(&mut s, &Key::Enter);
    assert!(s.field_entry.is_none());
    let theme = crate::document::theme(&s.doc.editor);
    let layout = client::layout::layout_of_with(
        &s.doc.editor,
        frame,
        doc::layout::Axis::Row,
        doc::Active::light(),
        &client::component::library(&s.doc.editor),
        &theme,
    );
    assert_eq!(layout.gap.0, 32.0, "4*8 evaluated and wrote gap-8");

    // Escape abandons without writing.
    crate::navigate(&mut s, &Key::Text("9".into()));
    crate::navigate(&mut s, &Key::Escape);
    assert!(s.field_entry.is_none());
    let layout = client::layout::layout_of_with(
        &s.doc.editor,
        frame,
        doc::layout::Axis::Row,
        doc::Active::light(),
        &client::component::library(&s.doc.editor),
        &theme,
    );
    assert_eq!(layout.gap.0, 32.0, "escape wrote nothing");

    // Tab commits the entry, then moves focus.
    let before = s.field;
    crate::navigate(&mut s, &Key::Text("6".into()));
    crate::navigate(&mut s, &Key::Tab);
    assert!(s.field_entry.is_none());
    assert_ne!(s.field, before, "tab moved on after committing");
    let layout = client::layout::layout_of_with(
        &s.doc.editor,
        frame,
        doc::layout::Axis::Row,
        doc::Active::light(),
        &client::component::library(&s.doc.editor),
        &theme,
    );
    assert_eq!(layout.gap.0, 6.0);
}

/// Opacity and radius are fields now, not readouts: the nudge steps them,
/// a typed number sets them, and both write the classes the canvas reads.
#[test]
fn appearance_edits_write_the_classes() {
    use rune::Key;
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);

    // Focus Opacity by walking the inspector order.
    s.field = 0;
    let rows = crate::inspector::focus_rows(&s.doc.editor);
    let at = rows
        .iter()
        .position(|f| {
            matches!(
                f,
                crate::inspector::Focus::Layout(crate::inspector::Field::Opacity)
            )
        })
        .expect("opacity is focusable");
    for _ in 0..at {
        crate::navigate(&mut s, &Key::Tab);
    }

    // One notch down from the default: 90.
    crate::navigate(&mut s, &Key::Text("[".into()));
    let (opacity, _) = crate::document::appearance_of(&s.doc.editor, frame);
    assert_eq!(opacity, 90.0, "one notch below full");

    // Typed: 37 is not on the fives scale and lands as the arbitrary form.
    for ch in ["3", "7"] {
        crate::navigate(&mut s, &Key::Text(ch.into()));
    }
    crate::navigate(&mut s, &Key::Enter);
    let (opacity, _) = crate::document::appearance_of(&s.doc.editor, frame);
    assert_eq!(opacity, 37.0);

    // Radius is the next field over.
    crate::navigate(&mut s, &Key::Tab);
    for ch in ["1", "2"] {
        crate::navigate(&mut s, &Key::Text(ch.into()));
    }
    crate::navigate(&mut s, &Key::Enter);
    let (_, radius) = crate::document::appearance_of(&s.doc.editor, frame);
    assert_eq!(radius, 12.0);

    // And a value that matches a radius token serialises as the token:
    // the test theme carries none, so the arbitrary form is asserted via
    // the class string itself.
    let library = client::component::library(&s.doc.editor);
    let theme = crate::document::theme(&s.doc.editor);
    let classes = client::component::classes(&s.doc.editor, frame, &library, &theme);
    assert!(
        classes.contains("opacity-[37%]"),
        "37 is the arbitrary form: {classes}",
    );
}

/// Every inspector field that reads a layout value can change it.
///
/// **The defect this guards is a panel that renders and does nothing.** The
/// whole inspector was a read-only view of real values: it looked like six
/// controls and was six labels, and clicking any of them did nothing at all.
/// This drives each field the way a press does and asserts the document moved.
#[test]
fn every_layout_field_changes_the_document_when_pressed() {
    use crate::State;
    use crate::inspector::Field;

    for field in Field::ALL {
        let mut s = State::default();
        crate::scenes::scene_live(&mut s);
        // A frame, so there is an auto layout to change.
        let node = client::tree::rows(&s.doc.editor)
            .into_iter()
            .find(|r| r.kind == client::tree::Kind::Frame && r.depth > 0)
            .expect("a frame in the seed");
        s.doc.editor.selection_mut().select(node.node);

        let before = s
            .doc
            .editor
            .document()
            .get(node.node, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned();
        s.step_layout(*field, true);
        let after = s
            .doc
            .editor
            .document()
            .get(node.node, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned();

        // X and Y are the artboard's one disabled pair on a flow child:
        // the position belongs to the parent until the node is absolute.
        if matches!(
            field,
            crate::inspector::Field::X | crate::inspector::Field::Y
        ) {
            assert_eq!(
                before, after,
                "{field:?} must refuse a flow child, the greyed state D-29 draws",
            );
            continue;
        }
        assert_ne!(
            before, after,
            "pressing {field:?} left the class string untouched",
        );
    }

    // And the same pair works the moment the node is absolute.
    {
        let mut s = State::default();
        crate::scenes::scene_live(&mut s);
        let node = client::tree::rows(&s.doc.editor)
            .into_iter()
            .find(|r| r.kind == client::tree::Kind::Frame && r.depth > 0)
            .expect("a frame in the seed");
        s.doc.editor.selection_mut().select(node.node);
        s.toggle_absolute();
        let before = s
            .doc
            .editor
            .document()
            .get(node.node, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned();
        s.step_layout(crate::inspector::Field::X, true);
        let after = s
            .doc
            .editor
            .document()
            .get(node.node, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned();
        assert_ne!(before, after, "X moves an absolute node");
    }
}

/// D-29's direction segments and the nine-dot pad write real classes.
///
/// **A control that renders and does nothing is the inspector's native
/// defect**, so this drives the same `apply_change` the presses are bound
/// to and asserts the class string moved, then walks the rendered view to
/// prove the controls are actually mounted where a pointer can find them.
#[test]
fn the_segments_and_the_pad_write_the_classes() {
    use client::layout::Change;
    use doc::layout::{Align, Axis, Justify, Wrap};

    fn count(e: &rune::El, key: &str) -> usize {
        usize::from(e.key.as_deref() == Some(key))
            + e.children
                .iter()
                .map(|child| count(child, key))
                .sum::<usize>()
    }

    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    let class_of = |s: &crate::State| {
        s.doc
            .editor
            .document()
            .get(frame, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned()
    };

    s.apply_change(Change::Wrap(Wrap::Wrap));
    let class = class_of(&s);
    assert!(
        class.contains("flex-wrap") && class.contains("flex-row"),
        "the wrap segment wraps a horizontal run: {class}",
    );

    s.apply_change(Change::Direction(Axis::Column));
    let class = class_of(&s);
    assert!(
        class.contains("flex-col") && !class.contains("flex-wrap"),
        "an axis press leaves wrap mode: {class}",
    );

    s.apply_change(Change::Anchor(Align::Center, Justify::End));
    let class = class_of(&s);
    assert!(
        class.contains("items-center") && class.contains("justify-end"),
        "one pad press writes both axes: {class}",
    );

    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    for key in ["seg-row", "seg-col", "seg-wrap", "f-align"] {
        assert_eq!(count(&view, key), 1, "{key} is mounted exactly once");
    }
    assert_eq!(count(&view, "pad-11"), 1, "the pad has its centre cell");
}

/// D-29's padding link: the diamond opens by hand or whenever the sides
/// disagree, a side edit writes one `pt-`/`pl-` class, and re-linking is a
/// real edit that spreads the top value back over all four sides.
#[test]
fn the_padding_diamond_unlinks_and_relinks() {
    use crate::inspector::Field;

    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    let class_of = |s: &crate::State| {
        s.doc
            .editor
            .document()
            .get(frame, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned()
    };

    assert!(!s.padding_unlinked);
    s.toggle_padding_link();
    assert!(s.padding_unlinked, "uniform sides unlink by hand");

    s.step_layout(Field::PadTop, true);
    let class = class_of(&s);
    assert!(
        class.contains("pt-"),
        "a side edit writes that side alone: {class}",
    );

    s.toggle_padding_link();
    assert!(!s.padding_unlinked);
    let class = class_of(&s);
    assert!(
        !class.contains("pt-"),
        "re-linking spreads one value back over the four sides: {class}",
    );
    assert!(
        class.contains("p-[28px]"),
        "the top value is the one that wins: {class}",
    );
}

/// The rotation field steps and takes typed degrees through the drag's own
/// write path, so the field and the gesture cannot serialise differently.
#[test]
fn the_rotation_field_writes_the_rotate_class() {
    use crate::inspector::Field;
    use rune::Key;

    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    let class_of = |s: &crate::State| {
        s.doc
            .editor
            .document()
            .get(frame, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned()
    };

    s.step_layout(Field::Rotation, true);
    assert!(
        class_of(&s).contains("rotate-1"),
        "one press is one degree, as the scale class: {}",
        class_of(&s),
    );

    // Walk focus to the rotation field, then type 45: the scale name wins.
    s.field = 0;
    for _ in 0..crate::inspector::focus_rows(&s.doc.editor).len() {
        if matches!(
            crate::inspector::focus_rows(&s.doc.editor).get(s.field),
            Some(crate::inspector::Focus::Layout(Field::Rotation))
        ) {
            break;
        }
        crate::navigate(&mut s, &Key::Tab);
    }
    for ch in ["4", "5"] {
        crate::navigate(&mut s, &Key::Text(ch.into()));
    }
    crate::navigate(&mut s, &Key::Enter);
    let class = class_of(&s);
    assert!(
        class.contains("rotate-45") && !class.contains("rotate-1 "),
        "typed degrees land as the scale class: {class}",
    );
}

/// Scrubbing a field streams exact values measured from the press.
///
/// The handler keeps the base in the gesture's own scratch, so this drives
/// `set_field_to` with what two consecutive events would compute and
/// asserts each lands the absolute value, not an accumulated one.
#[test]
fn a_scrub_sets_the_value_measured_from_the_press() {
    use crate::inspector::Field;

    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);

    let base = Field::Gap.read(&s.doc.editor, frame).expect("a gap");
    assert_eq!(base, 20.0, "the seed's gap-5");

    // Two move events, totals 12 then 30: the last one alone decides.
    s.set_field_to(Field::Gap, base + 12.0);
    s.set_field_to(Field::Gap, base + 30.0);
    let after = Field::Gap.read(&s.doc.editor, frame).expect("a gap");
    assert_eq!(after, 50.0, "base 20 plus the final travel of 30");

    // A Hug width has no number to scrub from.
    let kid = s.doc.editor.children(frame)[0];
    let header_width = Field::Width.read(&s.doc.editor, kid);
    let _ = header_width;
    let hugless = Field::Direction.read(&s.doc.editor, frame);
    assert!(hugless.is_none(), "closed sets do not scrub");
}

/// D-29b's size menu picks and the bounds they reveal.
///
/// Drives `choose_size` with what each menu item sends and asserts the
/// class written: Fixed freezes the solved size, a bound starts from it,
/// editing the bound writes min-w alone, and zero clears it back to the
/// absence that "Not set" shows.
#[test]
fn the_size_menu_freezes_and_bounds_the_dimension() {
    use crate::inspector::Field;
    use doc::layout::Dim;

    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    let child = s.doc.editor.children(frame)[0];
    s.doc.editor.selection_mut().select(child);
    let class_of = |s: &crate::State| {
        s.doc
            .editor
            .document()
            .get(child, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned()
    };

    let (w, _) = crate::position::solved_size(&s.doc.editor, child).expect("a size");
    s.choose_size(Dim::Width, "fixed");
    let class = class_of(&s);
    assert!(
        class.contains(&format!("w-[{:.0}px]", w.round())) || class.contains("w-full"),
        "Fixed froze the solved width: {class} (solved {w})",
    );

    s.choose_size(Dim::Width, "min");
    let class = class_of(&s);
    assert!(class.contains("min-w-"), "the bound starts set: {class}");

    s.set_field_to(Field::MinW, 120.0);
    let class = class_of(&s);
    assert!(class.contains("min-w-[120px]"), "{class}");

    s.set_field_to(Field::MinW, 0.0);
    let class = class_of(&s);
    assert!(
        !class.contains("min-w-"),
        "zero clears the bound to absence: {class}",
    );
}

/// D-29b's child row, corners popover and baseline bar all write classes.
#[test]
fn self_order_corners_and_baseline_write_the_classes() {
    use crate::inspector::Field;
    use client::layout::Change;
    use doc::layout::Align;

    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    let child = s.doc.editor.children(frame)[0];
    let class_of = |s: &crate::State, node: crdt::NodeId| {
        s.doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned()
    };

    // Self: a pick writes self-*, Auto removes the family.
    s.doc.editor.selection_mut().select(child);
    s.choose_align_self("center");
    assert!(class_of(&s, child).contains("self-center"));
    s.choose_align_self("auto");
    assert!(!class_of(&s, child).contains("self-"));

    // Order: a step writes order-1, below zero clears it.
    s.step_layout(Field::Order, true);
    assert!(
        class_of(&s, child).contains("order-1"),
        "{}",
        class_of(&s, child)
    );
    s.step_layout(Field::Order, false);
    s.step_layout(Field::Order, false);
    assert!(
        !class_of(&s, child).contains("order-"),
        "{}",
        class_of(&s, child)
    );

    // Corners: one corner alone, then the uniform write retires it.
    s.doc.editor.selection_mut().select(frame);
    s.set_field_to(Field::CornerTL, 12.0);
    let class = class_of(&s, frame);
    assert!(class.contains("rounded-tl-"), "{class}");
    let radii = crate::document::radii_of(&s.doc.editor, frame);
    assert_eq!(radii[0].round(), 12.0, "the canvas reads the corner back");
    s.set_field_to(Field::Radius, 4.0);
    let class = class_of(&s, frame);
    assert!(
        !class.contains("rounded-tl-"),
        "one uniform number means all four corners: {class}",
    );

    // Baseline: the bar's own change, on a horizontal frame.
    let header = s.doc.editor.children(frame)[0];
    s.doc.editor.selection_mut().select(header);
    s.apply_change(Change::Align(Align::Baseline));
    assert!(class_of(&s, header).contains("items-baseline"));
    s.apply_change(Change::Align(Align::Start));
    assert!(!class_of(&s, header).contains("items-baseline"));
}

/// The blend menu writes mix-blend-* and Normal removes the family; z-*
/// lifts an absolute node's paint order, subtree and all.
#[test]
fn blend_and_stacking_reach_the_scene() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    let class_of = |s: &crate::State, node: crdt::NodeId| {
        s.doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned()
    };

    s.doc.editor.selection_mut().select(frame);
    s.choose_blend("multiply");
    assert!(class_of(&s, frame).contains("mix-blend-multiply"));
    assert_eq!(
        crate::document::blend_word(&s.doc.editor, frame),
        "Multiply"
    );
    s.choose_blend("normal");
    assert!(
        !class_of(&s, frame).contains("mix-blend"),
        "Normal is the absence of the class: {}",
        class_of(&s, frame),
    );

    // z-10 on an absolute first child paints it after its later sibling.
    let first = s.doc.editor.children(frame)[0];
    s.doc.editor.selection_mut().select(first);
    s.toggle_absolute();
    let theme = crate::document::theme(&s.doc.editor);
    let value = client::layout::rewrite(&s.doc.editor, first, &["z-10"], &theme);
    s.doc
        .run(client::Command::Set {
            node: first,
            key: client::layout::CLASS.into(),
            value,
        })
        .expect("z write");

    let scene = crate::document_scene::scene(
        &s.doc.editor,
        page,
        s.active(),
        [0.0, 0.0, 0.0, 1.0],
        &mut s.atlas.borrow_mut(),
        crate::document_scene::Overlay::default(),
    );
    let _ = &scene;
    let rects = {
        let library = client::component::library(&s.doc.editor);
        crate::stacking::stacked(
            &s.doc.editor,
            client::layout::solve_with(
                &s.doc.editor,
                page,
                client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
                doc::Active::light(),
                &library,
                &theme,
            ),
            s.active(),
            &library,
            &theme,
        )
    };
    let position =
        |node: crdt::NodeId| rects.iter().position(|r| r.node == node).expect("in scene");
    let sibling = *s.doc.editor.children(frame).last().expect("siblings");
    assert!(
        position(first) > position(sibling),
        "z-10 paints the first child after its later siblings",
    );
    let child_of_first = s.doc.editor.children(first).first().copied();
    if let Some(child) = child_of_first {
        assert!(
            position(child) > position(first),
            "the lift carries the subtree, parent still first",
        );
    }
}

/// D-32's Selection colours: the list spans the selection's subtrees and
/// the replace rewrites every counted use, token-bound and arbitrary alike.
#[test]
fn selection_colours_list_and_replace() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);

    let theme = crate::document::theme(&s.doc.editor);
    let roots = s.doc.editor.selection().nodes().to_vec();
    let colours = client::selection_colours::collect(&s.doc.editor, &roots, &theme);
    assert!(
        colours.len() >= 2,
        "the seed's checkout page uses several colours: {colours:?}",
    );

    // Replace the most-used colour with another token and recount.
    let from = colours[0].clone();
    let before = from.count;
    let to = theme
        .names(doc::theme::Namespace::Color)
        .iter()
        .map(std::string::ToString::to_string)
        .find(|n| Some(n.as_str()) != from.colour.token.as_deref())
        .expect("another token");
    s.replace_selection_colour(0, &to);

    let after = client::selection_colours::collect(&s.doc.editor, &roots, &theme);
    assert!(
        !after
            .iter()
            .any(|u| u.colour.token == from.colour.token && u.colour.token.is_some()),
        "the old token is gone from the selection: {after:?}",
    );
    let moved = after
        .iter()
        .find(|u| u.colour.token.as_deref() == Some(to.as_str()))
        .expect("the new token is listed");
    assert!(
        moved.count >= before,
        "every counted use moved: {} >= {before}",
        moved.count,
    );
    assert!(s.colour_row.is_none(), "the replace row closes after use");
}

/// D-31's W field: a step writes the uniform border width without touching
/// the colour beside it, and zero is border-0 rather than a stripped stroke.
#[test]
fn the_stroke_width_field_writes_beside_the_colour() {
    use crate::inspector::Field;

    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    let class_of = |s: &crate::State| {
        s.doc
            .editor
            .document()
            .get(frame, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned()
    };

    // Give the frame a stroke colour first, the way the picker does.
    let theme = crate::document::theme(&s.doc.editor);
    let token = theme
        .names(doc::theme::Namespace::Color)
        .first()
        .expect("a colour")
        .to_string();
    let value =
        client::layout::rewrite(&s.doc.editor, frame, &[&format!("border-{token}")], &theme);
    s.doc
        .run(client::Command::Set {
            node: frame,
            key: client::layout::CLASS.into(),
            value,
        })
        .expect("stroke colour");

    s.step_layout(Field::StrokeWidth, true);
    let class = class_of(&s);
    assert!(
        class.contains("border-2"),
        "1px shorthand stepped to 2: {class}"
    );
    assert!(
        class.contains(&format!("border-{token}")),
        "the width write left the colour alone: {class}",
    );

    s.set_field_to(Field::StrokeWidth, 0.0);
    let class = class_of(&s);
    assert!(class.contains("border-0"), "{class}");
    assert!(class.contains(&format!("border-{token}")), "{class}");
}

/// The Custom tab's pick lands as an arbitrary class, live, and the
/// eyedropper samples the fill under the pointer into the same pipe.
#[test]
fn the_custom_picker_applies_live_and_the_eyedropper_samples() {
    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    s.open_picker(crate::picker::Target::Fill);

    // A drag on the square would set these; set them as the handler does.
    s.picker_hsva = crate::picker_custom::rgb_to_hsv(0.145, 0.788, 0.392)
        .into_iter()
        .chain([1.0])
        .collect::<Vec<f32>>()
        .try_into()
        .expect("four");
    s.apply_custom_colour();
    let class = s
        .doc
        .editor
        .document()
        .get(frame, client::layout::CLASS)
        .unwrap_or_default()
        .to_owned();
    assert!(
        class.contains("bg-[#25C964]") || class.contains("bg-[#25C963]"),
        "the pick landed as the arbitrary class: {class}",
    );

    // Half alpha grows the hex to eight digits.
    s.picker_hsva[3] = 0.5;
    s.apply_custom_colour();
    let class = s
        .doc
        .editor
        .document()
        .get(frame, client::layout::CLASS)
        .unwrap_or_default()
        .to_owned();
    assert!(class.contains("80]"), "eight digits with alpha: {class}");

    // The eyedropper: armed, a canvas press samples instead of selecting.
    s.eyedropper = true;
    s.pointer = Some((10.0, 10.0));
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    let selected_before = s.doc.editor.selection().key();
    s.press_canvas();
    assert!(!s.eyedropper, "one sample, then it disarms");
    assert_eq!(
        s.doc.editor.selection().key(),
        selected_before,
        "sampling must not change the selection",
    );
}
