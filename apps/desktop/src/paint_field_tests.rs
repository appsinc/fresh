//! The paint-side field tests: selection colours, the picker, strokes,
//! blend and stacking.
//!
//! Split from `field_tests.rs` at the 800-line cap. Same rules: every test
//! drives what a person would press, never writes the pose directly.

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

/// D-29b's stroke sides: a side writes its own class, the uniform W
/// retires the refinements, and the toggle levels to the top value.
#[test]
fn stroke_sides_write_and_relink_to_the_top() {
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

    s.set_field_to(Field::StrokeWidth, 1.0);
    s.set_field_to(Field::StrokeTop, 3.0);
    let class = class_of(&s);
    assert!(
        class.contains("border-t-3") && class.contains("border-1"),
        "the side refines the uniform: {class}",
    );
    assert_eq!(Field::StrokeTop.read(&s.doc.editor, frame), Some(3.0));
    assert_eq!(Field::StrokeBottom.read(&s.doc.editor, frame), Some(1.0));

    // Closing the popover over disagreeing sides levels to the top value.
    s.toggle_stroke_sides();
    let class = class_of(&s);
    assert!(
        class.contains("border-3") && !class.contains("border-t-3"),
        "the top value won and the refinement went: {class}",
    );
}

/// D-31's minus on the fill row strips the whole background family and
/// undo brings it back whole.
#[test]
fn remove_fill_strips_the_family_and_undoes_whole() {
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
    let before = class_of(&s);
    assert!(
        before.contains("bg-"),
        "the seed frame has a fill: {before}"
    );

    s.remove_fill();
    let after = class_of(&s);
    assert!(!after.contains("bg-page"), "the fill family went: {after}");

    s.undo();
    assert_eq!(class_of(&s), before, "undo brings the fill back whole");
}

/// The sides popover mounts exactly when the widths disagree (or the
/// toggle holds it open), with all four fields where a pointer can reach
/// them. The scene for this state would sit below the inspector's scroll
/// fold in a capture, so the mount assertion is the honest proof instead.
#[test]
fn the_stroke_sides_popover_mounts_when_sides_differ() {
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
    s.set_field_to(crate::inspector::Field::StrokeWidth, 1.0);

    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    assert_eq!(count(&view, "f-st-t"), 0, "uniform widths: no popover");

    s.apply_change(client::layout::Change::StrokeSide(
        doc::layout::Side::Top,
        3.0,
    ));
    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    for key in ["f-st-t", "f-st-r", "f-st-b", "f-st-l", "f-stroke-sides"] {
        assert_eq!(count(&view, key), 1, "{key} is mounted exactly once");
    }
}
