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
    s.press_canvas(&mut rune::Tx::default());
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

/// D-31's Effects and gradient controls write what the renderer draws:
/// add, edit a part, recolour, remove; the gradient entry with its layer
/// blend; every write a class the subset accepts.
#[test]
fn effects_and_gradient_controls_write_the_classes() {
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
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);

    // Shadows: add from the scale, edit a part (detaches to arbitrary),
    // recolour keeping alpha, remove everywhere.
    s.add_shadow(false);
    assert!(class_of(&s).contains("shadow-md"), "{}", class_of(&s));
    s.set_shadow_part(false, crate::effects::ShadowPart::Blur, 24.0);
    let class = class_of(&s);
    assert!(class.contains("shadow-["), "detached to arbitrary: {class}");
    let layers =
        client::shadow::shadows_with(&s.doc.editor, frame, doc::Active::light(), &library, &theme);
    assert_eq!(layers[0].blur, 24.0, "the part landed: {layers:?}");
    let alpha_before = layers[0].colour[3];
    s.set_shadow_colour(false, [1.0, 0.0, 0.0, alpha_before]);
    let layers =
        client::shadow::shadows_with(&s.doc.editor, frame, doc::Active::light(), &library, &theme);
    assert!(layers[0].colour[0] > 0.99, "{layers:?}");
    s.add_shadow(true);
    assert!(class_of(&s).contains("inset-shadow-sm"), "{}", class_of(&s));
    s.remove_shadow(false);
    let class = class_of(&s);
    assert!(
        !class.contains("shadow-[") && class.contains("inset-shadow-sm"),
        "the outer family went, the inner stayed: {class}",
    );

    // Gradient: add defaults from the current fill, blend, remove.
    s.add_gradient();
    let class = class_of(&s);
    assert!(
        class.contains("bg-linear-to-b") && class.contains("to-transparent"),
        "{class}",
    );
    let before = class.clone();
    s.add_gradient();
    assert_eq!(class_of(&s), before, "a second press changes nothing");
    s.choose_layer_blend("multiply");
    assert!(
        class_of(&s).contains("bg-blend-multiply"),
        "{}",
        class_of(&s)
    );
    s.choose_layer_blend("normal");
    assert!(!class_of(&s).contains("bg-blend"), "{}", class_of(&s));
    s.remove_gradient();
    let class = class_of(&s);
    assert!(
        !class.contains("bg-linear")
            && !class.contains("from-")
            && !class.contains("to-transparent"),
        "the whole image layer went: {class}",
    );

    // Everything written along the way stayed inside the subset.
    let (_, report) = doc::class::parse(&class_of(&s), &theme);
    assert!(report.rejects().is_empty(), "{:?}", report.rejects());
}

/// The blur rows and the stroke style well: add from the scale, detach to
/// an arbitrary radius, the two families stay out of each other's way, and
/// the style keywords replace one another with Solid as absence.
#[test]
fn blur_and_stroke_style_controls_write_the_classes() {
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
    let has =
        |s: &crate::State, token: &str| class_of(s).split_whitespace().any(|part| part == token);
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);

    // Layer blur: the scale step, then the Radius field detaches it.
    s.add_blur(false);
    assert!(has(&s, "blur-md"), "{}", class_of(&s));
    assert_eq!(s.effect_open, Some(crate::effects::Effect::LayerBlur));
    s.set_blur_radius(false, 8.0);
    assert!(
        has(&s, "blur-[8px]") && !has(&s, "blur-md"),
        "detached to arbitrary: {}",
        class_of(&s),
    );

    // Backdrop beside it: neither family eats the other.
    s.add_blur(true);
    assert!(
        has(&s, "backdrop-blur-md") && has(&s, "blur-[8px]"),
        "{}",
        class_of(&s),
    );
    s.remove_blur(false);
    assert!(
        !has(&s, "blur-[8px]") && has(&s, "backdrop-blur-md"),
        "the layer family went, the backdrop stayed: {}",
        class_of(&s),
    );
    let radius =
        client::blur::backdrop_with(&s.doc.editor, frame, doc::Active::light(), &library, &theme);
    assert!(radius.is_some(), "the panel's reader sees what it wrote");
    s.remove_blur(true);
    assert!(!class_of(&s).contains("backdrop-blur"), "{}", class_of(&s));

    // Stroke style: the keywords replace one another, Solid is absence.
    s.set_stroke_style("dashed");
    assert!(has(&s, "border-dashed"), "{}", class_of(&s));
    s.set_stroke_style("dotted");
    assert!(
        has(&s, "border-dotted") && !has(&s, "border-dashed"),
        "{}",
        class_of(&s),
    );
    s.set_stroke_style("solid");
    assert!(
        !class_of(&s).contains("border-dotted") && !class_of(&s).contains("border-solid"),
        "Solid strips the family rather than writing a default: {}",
        class_of(&s),
    );

    // Everything written along the way stayed inside the subset.
    let (_, report) = doc::class::parse(&class_of(&s), &theme);
    assert!(report.rejects().is_empty(), "{:?}", report.rejects());
}

/// The gradient editor's writes: kind swaps keep the stops, the angle
/// becomes an explicit class, a stop's position and colour land on the
/// right stem, and everything stays in the subset.
#[test]
fn the_gradient_editor_writes_kind_angle_and_stops() {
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

    s.add_gradient();
    s.choose_gradient_kind("conic");
    let class = class_of(&s);
    assert!(
        class.contains("bg-conic") && class.contains("to-transparent"),
        "the kind swapped and the stops survived: {class}",
    );

    s.set_gradient_angle(45.0);
    assert!(class_of(&s).contains("bg-conic-45"), "{}", class_of(&s));

    s.choose_gradient_kind("linear");
    s.set_gradient_angle(90.0);
    assert!(class_of(&s).contains("bg-linear-90"), "{}", class_of(&s));

    s.set_stop_position(0, 25.0);
    assert!(class_of(&s).contains("from-25%"), "{}", class_of(&s));
    s.set_stop_colour(2, "17C964");
    assert!(class_of(&s).contains("to-[#17C964]"), "{}", class_of(&s));

    let theme = crate::document::theme(&s.doc.editor);
    let (_, report) = doc::class::parse(&class_of(&s), &theme);
    assert!(report.rejects().is_empty(), "{:?}", report.rejects());
}

/// The paint sections mount where a pointer can reach them: the gradient
/// entry with its editor and blend row, and the effect row with its part
/// editor. The capture shows the inspector's top fold, so the walk is the
/// proof, as it is for the stroke popover.
#[test]
fn the_paint_sections_mount_once_each() {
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
    // A stroke, so the style well has a row to live on.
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
    s.add_gradient();
    s.add_shadow(false);
    s.add_blur(false);
    s.add_blur(true);
    s.gradient_open = true;
    s.effect_open = Some(crate::effects::Effect::Drop);

    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    for key in [
        "grad-row",
        "grad-edit",
        "grad-kind",
        "grad-blend-pick",
        "fx-outer",
        "fx-edit-o",
        "fx-x",
        "fx-blur",
        "fx-bblur",
        "st-style",
        "fill-add",
        "fx-add",
    ] {
        assert_eq!(count(&view, key), 1, "{key} is mounted exactly once");
    }

    // The open editor follows the row: a blur's one field mounts when its
    // row is the open one, and the shadow's four leave with it.
    s.effect_open = Some(crate::effects::Effect::LayerBlur);
    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    assert_eq!(count(&view, "fx-radius"), 1, "the Radius field is up");
    assert_eq!(count(&view, "fx-edit-o"), 0, "the shadow editor is not");
}

/// A gradient-only fill shows the solid row as Not set: the shape keyword
/// lives in the same bg- namespace and once rendered as `000000
/// linear-to-r 0%`, a colour that failed to parse dressed as a value.
#[test]
fn a_gradient_only_fill_does_not_wear_the_shape_keyword_as_a_colour() {
    fn texts(e: &rune::El, out: &mut Vec<String>) {
        if let Some(spec) = &e.text {
            out.push(spec.content.to_string());
        }
        for child in &e.children {
            texts(child, out);
        }
    }
    fn find<'a>(e: &'a rune::El, key: &str) -> Option<&'a rune::El> {
        if e.key.as_deref() == Some(key) {
            return Some(e);
        }
        e.children.iter().find_map(|child| find(child, key))
    }

    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    s.remove_fill();
    s.add_gradient();

    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    let row = find(&view, "fill-row").expect("the solid fill row mounts");
    let mut words = Vec::new();
    texts(row, &mut words);
    assert!(
        words.iter().any(|w| w == crate::document::EMPTY),
        "no solid colour reads as Not set: {words:?}",
    );
    assert!(
        !words.iter().any(|w| w.contains("linear")),
        "the gradient shape stays out of the solid row: {words:?}",
    );
}

/// The same defect's second face, caught by the 0045 capture: an image-only
/// fill wore the asset url as a solid token. Every image-layer spelling in
/// the bg- namespace stays out of the solid row.
#[test]
fn an_image_only_fill_does_not_wear_the_url_as_a_colour() {
    fn texts(e: &rune::El, out: &mut Vec<String>) {
        if let Some(spec) = &e.text {
            out.push(spec.content.to_string());
        }
        for child in &e.children {
            texts(child, out);
        }
    }
    fn find<'a>(e: &'a rune::El, key: &str) -> Option<&'a rune::El> {
        if e.key.as_deref() == Some(key) {
            return Some(e);
        }
        e.children.iter().find_map(|child| find(child, key))
    }

    let mut s = crate::State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    s.remove_fill();
    let theme = crate::document::theme(&s.doc.editor);
    let value = client::layout::rewrite(
        &s.doc.editor,
        frame,
        &[
            "bg-[url(assets/0123456789abcdef0123456789abcdef.png)]",
            "bg-cover",
        ],
        &theme,
    );
    s.doc
        .run(client::Command::Set {
            node: frame,
            key: client::layout::CLASS.into(),
            value,
        })
        .expect("image fill");

    let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
    let row = find(&view, "fill-row").expect("the solid fill row mounts");
    let mut words = Vec::new();
    texts(row, &mut words);
    assert!(
        words.iter().any(|w| w == crate::document::EMPTY),
        "no solid colour reads as Not set: {words:?}",
    );
    assert!(
        !words
            .iter()
            .any(|w| w.contains("url(") || w.contains("cover")),
        "the image layer stays out of the solid row: {words:?}",
    );
}
