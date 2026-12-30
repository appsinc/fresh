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
