//! What the live editor has to keep being true.
//!
//! Split from `live.rs` at the 800-line cap, which is why `scenes.rs` and
//! `shell_tests.rs` exist too. Nothing here changed in the move.

use super::State;
use crate::inspector::{Field, Focus, focus_rows};
use crate::{Handled, navigate};
use client::tree;
use rune::Key;

/// The selected node's layout, as the inspector reads it.
fn layout(s: &State) -> doc::Layout {
    let node = s.doc.editor.selection().key().expect("a selection");
    let theme = crate::document::theme(&s.doc.editor);
    let parent = client::layout::parent_axis(&s.doc.editor, node, &theme);
    client::layout::layout_of_with(
        &s.doc.editor,
        node,
        parent,
        s.active(),
        &client::component::library(&s.doc.editor),
        &theme,
    )
}

/// Move the inspector's focus to `field`.
fn focus(s: &mut State, field: Field) {
    focus_on(s, &Focus::Layout(field));
}

/// Tab until the focus is on `want`.
///
/// Searches the **unified** list rather than `Field::ALL`. It used to index
/// the latter, which silently stopped meaning the same thing the moment
/// variant rows joined the order — `focus(Gap)` landed on a variant and
/// the tests kept passing while asserting nothing they claimed.
fn focus_on(s: &mut State, want: &Focus) {
    let rows = focus_rows(&s.doc.editor);
    let at = rows
        .iter()
        .position(|f| f == want)
        .unwrap_or_else(|| panic!("no row for {want:?} in {rows:?}"));
    for _ in 0..=rows.len() {
        if s.field == at {
            return;
        }
        navigate(s, &Key::Tab);
    }
    panic!("tab never reached {want:?}");
}

/// The loop `paths.md` asks for: select a node, change a property, undo it.
///
/// Driven through `navigate` rather than by calling the editor, because the
/// claim is that the *keyboard* reaches the document — calling `Editor`
/// directly would prove only that the engine works, which its own suite
/// already does.
fn live() -> State {
    State {
        live: true,
        ..State::default()
    }
}

#[test]
fn the_live_screen_opens_on_the_artboards_selection() {
    let s = live();
    let rows = tree::rows(&s.doc.editor);
    let selected = rows.iter().find(|r| r.selected).expect("a selection");
    assert_eq!(selected.label, "Button · Primary");
}

#[test]
fn down_and_up_move_the_selection_through_the_tree() {
    let mut s = live();
    let before = s.doc.editor.selection().key().expect("a selection");

    assert_eq!(navigate(&mut s, &Key::Down), Handled::Commit);
    let after = s.doc.editor.selection().key().expect("still selected");
    assert_ne!(after, before, "down must move");

    assert_eq!(navigate(&mut s, &Key::Up), Handled::Commit);
    assert_eq!(
        s.doc.editor.selection().key(),
        Some(before),
        "up must return"
    );
}

#[test]
fn selection_movement_clamps_rather_than_wrapping() {
    let mut s = live();
    // Walk to the bottom and keep pressing.
    for _ in 0..40 {
        navigate(&mut s, &Key::Down);
    }
    let bottom = s.doc.editor.selection().key().expect("a selection");
    navigate(&mut s, &Key::Down);
    assert_eq!(
        s.doc.editor.selection().key(),
        Some(bottom),
        "must not wrap"
    );
}

#[test]
fn a_bracket_changes_the_focused_field_and_z_puts_it_back() {
    let mut s = live();
    focus(&mut s, Field::Gap);
    let before = layout(&s).gap;

    assert_eq!(navigate(&mut s, &Key::Text("]".into())), Handled::Commit);
    assert_ne!(layout(&s).gap, before, "the gap must change");
    assert!(s.doc.editor.history().can_undo(), "and it must be undoable");

    assert_eq!(navigate(&mut s, &Key::Text("z".into())), Handled::Commit);
    assert_eq!(layout(&s).gap, before, "undo must restore it");
}

#[test]
fn the_focused_field_is_the_one_that_moves() {
    // Two tables — `Field::ALL` and the inspector's rows — have to agree,
    // and the way they stop agreeing is one of them gaining an entry.
    let mut s = live();
    focus(&mut s, Field::Padding);
    let before = layout(&s);
    navigate(&mut s, &Key::Text("]".into()));
    let after = layout(&s);
    assert_ne!(after.padding, before.padding, "padding is focused");
    assert_eq!(after.gap, before.gap, "gap is not");
    assert_eq!(after.axis, before.axis, "nor is direction");
}

#[test]
fn direction_cycles_rather_than_clamping() {
    // A closed set of four has no meaningful end, unlike the layer tree —
    // so this wraps where selection movement deliberately does not.
    let mut s = live();
    focus(&mut s, Field::Direction);
    let start = layout(&s).axis;

    let mut seen = vec![start];
    for _ in 0..4 {
        navigate(&mut s, &Key::Text("]".into()));
        seen.push(layout(&s).axis);
    }

    assert_eq!(seen[4], start, "four presses must come back round");
    let mut distinct = seen[..4].to_vec();
    distinct.dedup();
    assert_eq!(distinct.len(), 4, "and visit all four on the way: {seen:?}");
}

#[test]
fn stepping_back_is_the_inverse_of_stepping_forward() {
    let mut s = live();
    focus(&mut s, Field::Align);
    let before = layout(&s).align;
    navigate(&mut s, &Key::Text("]".into()));
    navigate(&mut s, &Key::Text("[".into()));
    assert_eq!(layout(&s).align, before);
}

#[test]
fn y_redoes_what_z_undid() {
    let mut s = live();
    focus(&mut s, Field::Gap);
    navigate(&mut s, &Key::Text("]".into()));
    let edited = layout(&s).gap;

    navigate(&mut s, &Key::Text("z".into()));
    navigate(&mut s, &Key::Text("y".into()));
    assert_eq!(layout(&s).gap, edited);
}

#[test]
fn padding_does_not_go_negative() {
    let mut s = live();
    focus(&mut s, Field::Padding);
    for _ in 0..40 {
        navigate(&mut s, &Key::Text("[".into()));
    }
    assert_eq!(layout(&s).padding, [0.0; 4]);
}

#[test]
fn a_converts_a_plain_frame_to_auto_layout() {
    let mut s = live();
    // A plain frame, not the instance the seed opens on: an instance
    // inherits its component's layout, so there would be nothing to
    // convert and the key would correctly pass through.
    let node = client::tree::rows(&s.doc.editor)
        .iter()
        .find(|row| row.kind == client::tree::Kind::Frame)
        .expect("a frame")
        .node;
    s.doc.editor.selection_mut().select(node);
    s.doc
        .editor
        .run(client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value: "w-full h-10".to_string(),
        })
        .expect("set");
    assert!(!layout(&s).flex);

    assert_eq!(navigate(&mut s, &Key::Text("a".into())), Handled::Commit);
    assert!(layout(&s).flex, "A must convert it");
}

#[test]
fn a_on_a_frame_that_is_already_auto_layout_passes_through() {
    // Rather than pushing a no-op onto the undo stack. The seed opens on
    // an instance, whose flex comes from its component — which is exactly
    // the case that would have been missed if `to_auto_layout` read the
    // instance's own class alone.
    let mut s = live();
    assert!(layout(&s).flex, "the seed is auto layout");
    assert_eq!(navigate(&mut s, &Key::Text("a".into())), Handled::No);
}

#[test]
fn a_run_of_nudges_is_one_undo_step() {
    // Holding `]` is one gesture. Coalescing is `crates/client`'s, and this
    // asserts the shell actually benefits from it rather than defeating it
    // by routing each key somewhere different.
    let mut s = live();
    for _ in 0..5 {
        navigate(&mut s, &Key::Text("]".into()));
    }
    assert_eq!(
        s.doc.editor.history().undo_depth(),
        1,
        "five keys, one step"
    );
}

#[test]
fn undo_with_nothing_to_undo_passes_the_key_through() {
    // Otherwise `z` would silently swallow a key the gallery might want.
    let mut s = live();
    assert_eq!(navigate(&mut s, &Key::Text("z".into())), Handled::No);
}

#[test]
fn e_leaves_live_mode_and_the_gallery_keys_work_again() {
    let mut s = live();
    assert_eq!(navigate(&mut s, &Key::Text("e".into())), Handled::Commit);
    assert!(!s.live);
    // Arrows are the gallery's again.
    let screen = s.screen;
    navigate(&mut s, &Key::Down);
    assert_ne!(
        s.screen, screen,
        "down must change screen outside live mode"
    );
}

#[test]
fn the_theme_key_still_works_inside_live_mode() {
    let mut s = live();
    let before = s.theme;
    assert_eq!(navigate(&mut s, &Key::Text("t".into())), Handled::Commit);
    assert_ne!(s.theme, before);
    assert!(s.live, "the theme key must not drop out of live mode");
}

#[test]
fn the_gallery_is_untouched_when_live_is_off() {
    let mut s = State::default();
    assert!(!s.live);
    let screen = s.screen;
    navigate(&mut s, &Key::Down);
    assert_ne!(s.screen, screen);
    // And the arrows never reached the document.
    assert!(!s.doc.editor.history().can_undo());
}
/// The edited scene must actually **reflow**, not merely differ.
///
/// Two screenshots captioned before and after that show the same thing
/// read as a pass. The first version of this asserted the class string
/// changed, which it did — while the picture stayed identical, because the
/// edit was padding on a frame with no children.
#[test]
fn the_edited_scene_moves_the_page() {
    let mut plain = State::default();
    crate::scenes::scene_live(&mut plain);
    let mut edited = State::default();
    crate::scenes::scene_edited(&mut edited);

    let rects = |s: &State| {
        let theme = crate::document::theme(&s.doc.editor);
        let page = crate::document::page(&s.doc.editor).expect("a page");
        client::layout::solve(
            &s.doc.editor,
            page,
            client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
            s.active(),
            &theme,
        )
    };

    let before = rects(&plain);
    let after = rects(&edited);
    assert_eq!(before.len(), after.len(), "no layer may appear or vanish");
    let moved = before
        .iter()
        .zip(&after)
        .filter(|(a, b)| (a.y - b.y).abs() > 0.5)
        .count();
    assert!(
        moved >= 3,
        "the edit must move the page, not just its class: {moved} of {} layers moved",
        before.len()
    );
    assert!(edited.doc.editor.history().can_undo(), "and it is undoable");
}
#[test]
fn m_flips_the_documents_mode_and_leaves_the_chrome_alone() {
    // The pair that must never be wired together: `t` is the editor's
    // theme, `m` is the artwork's mode.
    let mut s = live();
    let chrome = s.theme;
    assert!(!s.mode_dark);

    assert_eq!(navigate(&mut s, &Key::Text("m".into())), Handled::Commit);
    assert!(s.mode_dark, "the document's mode flipped");
    assert_eq!(s.theme, chrome, "the editor's theme did not");

    assert_eq!(navigate(&mut s, &Key::Text("t".into())), Handled::Commit);
    assert_ne!(s.theme, chrome, "the chrome flipped");
    assert!(s.mode_dark, "and the document's mode did not");
}

#[test]
fn the_mode_repaints_without_touching_the_document() {
    let mut s = live();
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let before = s
        .doc
        .editor
        .document()
        .get(page, client::layout::CLASS)
        .map(str::to_string);
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    let light = client::paint::fill_with(&s.doc.editor, page, s.active(), &library, &theme);

    navigate(&mut s, &Key::Text("m".into()));
    let dark = client::paint::fill_with(&s.doc.editor, page, s.active(), &library, &theme);

    assert_ne!(light, dark, "the canvas must repaint");
    assert_eq!(
        s.doc
            .editor
            .document()
            .get(page, client::layout::CLASS)
            .map(str::to_string),
        before,
        "and no class string may change"
    );
    assert!(
        !s.doc.editor.history().can_undo(),
        "a mode switch is a view change, not an edit"
    );
}

#[test]
fn v_edits_a_variable_and_z_puts_it_back() {
    let mut s = live();
    let theme = crate::document::theme(&s.doc.editor);
    let before = crate::document::brand_token(&theme, s.active()).expect("a brand");

    assert_eq!(navigate(&mut s, &Key::Text("v".into())), Handled::Commit);
    let after = crate::document::brand_token(&crate::document::theme(&s.doc.editor), s.active())
        .expect("a brand");
    assert_ne!(after.2, before.2, "the variable changed");
    assert!(s.doc.editor.history().can_undo(), "and it is an edit");

    navigate(&mut s, &Key::Text("z".into()));
    let undone = crate::document::brand_token(&crate::document::theme(&s.doc.editor), s.active())
        .expect("a brand");
    assert_eq!(undone.2, before.2);
}

#[test]
fn a_variable_edit_repaints_every_node_that_uses_it() {
    // What a variable is for. The seed's button and nothing else carries
    // `bg-brand`, so this also pins that the edit is not global.
    let mut s = live();
    let theme = crate::document::theme(&s.doc.editor);
    let fills = |s: &State, theme: &doc::theme::Theme| {
        client::tree::rows(&s.doc.editor)
            .iter()
            .map(|r| {
                client::paint::fill_with(
                    &s.doc.editor,
                    r.node,
                    s.active(),
                    &client::component::library(&s.doc.editor),
                    theme,
                )
            })
            .collect::<Vec<_>>()
    };
    let before = fills(&s, &theme);

    navigate(&mut s, &Key::Text("v".into()));
    let after = fills(&s, &crate::document::theme(&s.doc.editor));

    let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
    assert_eq!(changed, 1, "exactly the layers using the token moved");
}

#[test]
fn the_mode_scene_differs_from_the_plain_one_in_paint_and_not_in_chrome() {
    let mut plain = State::default();
    crate::scenes::scene_live(&mut plain);
    let mut moded = State::default();
    crate::scenes::scene_mode(&mut moded);

    assert_eq!(plain.theme, moded.theme, "the chrome is identical");
    assert_ne!(plain.mode_dark, moded.mode_dark);
    let page = crate::document::page(&plain.doc.editor).expect("a page");
    let theme = crate::document::theme(&plain.doc.editor);
    assert_ne!(
        client::paint::fill(&plain.doc.editor, page, plain.active(), &theme),
        client::paint::fill(&moded.doc.editor, page, moded.active(), &theme),
    );
}
#[test]
fn tab_walks_variants_then_layout_in_one_order() {
    // Two lists that agree by luck is how the drawn row and the edited row
    // drift. Both panels read `focus_rows`.
    let s = live();
    let rows = focus_rows(&s.doc.editor);
    assert_eq!(
        rows.iter().take(2).cloned().collect::<Vec<_>>(),
        vec![
            Focus::Variant("variant".to_string()),
            Focus::Variant("size".to_string())
        ],
        "the seed opens on an instance of Button"
    );
    assert!(matches!(rows[2], Focus::Layout(Field::Direction)));
    assert_eq!(rows.len(), 2 + Field::ALL.len());
}

#[test]
fn a_frame_has_no_variant_rows() {
    let mut s = live();
    let frame = client::tree::rows(&s.doc.editor)
        .iter()
        .find(|row| row.kind == client::tree::Kind::Frame)
        .expect("a frame")
        .node;
    s.doc.editor.selection_mut().select(frame);
    assert_eq!(focus_rows(&s.doc.editor).len(), Field::ALL.len());
}

#[test]
fn a_bracket_on_a_variant_row_changes_the_variant_and_z_puts_it_back() {
    let mut s = live();
    let node = s.doc.editor.selection().key().expect("a selection");
    focus_on(&mut s, &Focus::Variant("variant".to_string()));
    let before = selected_variant(&s, node, "variant");

    assert_eq!(navigate(&mut s, &Key::Text("]".into())), Handled::Commit);
    assert_ne!(selected_variant(&s, node, "variant"), before);

    navigate(&mut s, &Key::Text("z".into()));
    assert_eq!(selected_variant(&s, node, "variant"), before);
}

#[test]
fn a_variant_change_repaints_the_canvas() {
    // The claim that matters: it reaches the pixels, not only the props.
    let mut s = live();
    let node = s.doc.editor.selection().key().expect("a selection");
    let fill = |s: &State| {
        client::paint::fill_with(
            &s.doc.editor,
            node,
            s.active(),
            &client::component::library(&s.doc.editor),
            &crate::document::theme(&s.doc.editor),
        )
    };
    focus_on(&mut s, &Focus::Variant("variant".to_string()));
    let before = fill(&s);
    navigate(&mut s, &Key::Text("]".into()));
    assert_ne!(fill(&s), before, "primary became ghost");
}

#[test]
fn an_override_survives_a_variant_change_through_the_keyboard() {
    // End to end, through `navigate`, because the claim is about the
    // product and not about `crates/client`, whose own suite covers it.
    let mut s = live();
    let node = s.doc.editor.selection().key().expect("a selection");

    // Give the instance an override by nudging a layout field.
    focus(&mut s, Field::Padding);
    navigate(&mut s, &Key::Text("]".into()));
    let override_class = s
        .doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .expect("an override")
        .to_string();
    assert!(!override_class.is_empty());

    focus_on(&mut s, &Focus::Variant("variant".to_string()));
    navigate(&mut s, &Key::Text("]".into()));

    assert_eq!(
        s.doc.editor.document().get(node, client::layout::CLASS),
        Some(override_class.as_str()),
        "the variant change must not touch the override"
    );
}

#[test]
fn s_swaps_the_component_and_keeps_the_override() {
    let mut s = live();
    let node = s.doc.editor.selection().key().expect("a selection");
    focus(&mut s, Field::Padding);
    navigate(&mut s, &Key::Text("]".into()));
    let kept = s
        .doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .expect("an override")
        .to_string();

    assert_eq!(navigate(&mut s, &Key::Text("s".into())), Handled::Commit);
    assert_eq!(
        s.doc.editor.document().get(node, client::tree::TAG),
        Some("LineItem")
    );
    assert_eq!(
        s.doc.editor.document().get(node, client::layout::CLASS),
        Some(kept.as_str()),
        "a swap must not touch the override"
    );

    navigate(&mut s, &Key::Text("s".into()));
    assert_eq!(
        s.doc.editor.document().get(node, client::tree::TAG),
        Some("Button"),
        "and it swaps back"
    );
}

/// What an instance has selected on one axis, as the panel shows it.
fn selected_variant(s: &State, node: crdt::NodeId, axis: &str) -> String {
    let library = client::component::library(&s.doc.editor);
    let tree = client::component::component_of(&s.doc.editor, node, &library).expect("a component");
    client::component::axes(&s.doc.editor, node, tree)
        .into_iter()
        .find(|a| a.name == axis)
        .expect("an axis")
        .selected
}
#[test]
fn the_variant_scene_changes_the_variant_and_keeps_the_override() {
    // Three captures that differ only in ways nobody can name would read as
    // a pass. This pins what each one is for.
    let mut base = State::default();
    crate::scenes::scene_overridden(&mut base);
    let mut switched = State::default();
    crate::scenes::scene_variant(&mut switched);
    let mut swapped = State::default();
    crate::scenes::scene_swapped(&mut swapped);

    let node = base.doc.editor.selection().key().expect("a selection");
    let class = |s: &State| {
        s.doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default()
            .to_string()
    };

    assert!(!class(&base).is_empty(), "the override exists");
    assert_eq!(class(&switched), class(&base), "and survives the variant");
    assert_eq!(class(&swapped), class(&base), "and survives the swap");

    assert_ne!(
        selected_variant(&switched, node, "variant"),
        selected_variant(&base, node, "variant"),
        "the variant actually changed"
    );
    assert_eq!(
        swapped.doc.editor.document().get(node, client::tree::TAG),
        Some("LineItem"),
        "and the swap actually swapped"
    );
}

/// Clicking the canvas selects what is under the pointer.
///
/// **The whole point of a canvas.** Until this, the only way to change the
/// selection was the keyboard, and a designer's first instinct is to click the
/// thing. The test aims at a rect's centre rather than a remembered coordinate,
/// so it keeps testing the hit test rather than a layout that happened once.
#[test]
fn a_click_on_the_canvas_selects_the_node_under_it() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let active = s.active();

    // Start from a node that is *not* selected, so a pass cannot come from
    // the seed's own selection staying put.
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    let rects = client::layout::solve_with(
        &s.doc.editor,
        page,
        client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
        active,
        &library,
        &theme,
    );
    let target = rects
        .iter()
        .rev()
        .find(|r| !s.doc.editor.selection().contains(r.node) && r.w > 1.0 && r.h > 1.0)
        .expect("a leaf that is not already selected");

    // The pointer is in slot-local points; the scene is inset from the slot.
    s.pointer = Some((
        target.x + crate::document_scene::INSET + target.w / 2.0,
        target.y + crate::document_scene::INSET + target.h / 2.0,
    ));
    s.select_at_pointer();

    assert_eq!(
        s.doc.editor.selection().key(),
        Some(target.node),
        "the click selected the node whose rect contains the pointer",
    );
}

/// Clicking past the page clears the selection, which is how D-15 is reached.
#[test]
fn a_click_on_empty_canvas_clears_the_selection() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    assert!(
        s.doc.editor.selection().key().is_some(),
        "the seed starts with something selected",
    );

    // Far past the page, which is `PAGE` wide plus the inset either side.
    s.pointer = Some((
        crate::document::PAGE.0 + crate::document_scene::INSET * 4.0,
        10.0,
    ));
    s.select_at_pointer();

    assert_eq!(
        s.doc.editor.selection().key(),
        None,
        "clicking nothing selects nothing",
    );
}

/// A press with no pointer behind it selects nothing.
///
/// Guards the one way the last-move-wins approach could go wrong: a synthetic
/// press, or a press after the pointer left, must not act on a stale position.
#[test]
fn a_press_with_no_pointer_changes_nothing() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let before = s.doc.editor.selection().key();
    s.pointer = None;
    s.select_at_pointer();
    assert_eq!(s.doc.editor.selection().key(), before);
}

/// A selection draws eight handles, on its corners and edge midpoints.
///
/// **Counted and placed, not merely present.** A handle in the wrong place is
/// still a handle, and the defect that would ship is eight of them bunched at
/// one corner, which a "the scene grew" assertion passes happily.
#[test]
fn a_selection_draws_eight_handles_on_its_corners_and_edges() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let active = s.active();

    let node = s.doc.editor.selection().key().expect("a selection");
    // **The selected node's own rect, from the same solve the scene runs.**
    // Looking it up in the scene by size instead matched a different node that
    // happened to share the button's dimensions, and the test failed against
    // handles that were in exactly the right place.
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    let solved = client::layout::solve_with(
        &s.doc.editor,
        page,
        client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
        active,
        &library,
        &theme,
    )
    .into_iter()
    .find(|r| r.node == node)
    .expect("the selection is in the solve");
    let (x, y, w, h) = (
        solved.x + crate::document_scene::INSET,
        solved.y + crate::document_scene::INSET,
        solved.w,
        solved.h,
    );
    let scene = crate::document_scene::scene(&s.doc.editor, active, [0.0, 0.0, 0.0, 0.0]);

    let handles: Vec<[f32; 4]> = scene
        .nodes()
        .iter()
        .map(|n| n.rect)
        .filter(|r| (r[2] - 7.0).abs() < 0.01 && (r[3] - 7.0).abs() < 0.01)
        .collect();
    assert_eq!(handles.len(), 8, "eight handles, one per corner and edge");

    let centres: Vec<(f32, f32)> = handles.iter().map(|r| (r[0] + 3.5, r[1] + 3.5)).collect();
    for want in [
        (x, y),
        (x + w / 2.0, y),
        (x + w, y),
        (x + w, y + h / 2.0),
        (x + w, y + h),
        (x + w / 2.0, y + h),
        (x, y + h),
        (x, y + h / 2.0),
    ] {
        assert!(
            centres
                .iter()
                .any(|c| (c.0 - want.0).abs() < 0.01 && (c.1 - want.1).abs() < 0.01),
            "a handle is centred on {want:?}; found {centres:?}",
        );
    }
}

/// A new file can be built on, which is the state every file starts in.
///
/// **This is the defect this test exists for.** `insert_here` asked for the
/// page first and returned when there was none, so on an empty document every
/// creation tool was inert: pick Text on a new file, click the canvas, nothing
/// happens, and no amount of clicking ever produces a first node. The root is
/// always there, so an empty document inserts into it.
#[test]
fn a_tool_can_create_the_first_node_in_an_empty_document() {
    let mut s = State::default();
    // An empty document, like a file the server has just created.
    s.doc = client::Live::new(
        client::Editor::new(1),
        sync::NativeSocket::offline(),
        "offline",
    );
    assert!(
        client::tree::rows(&s.doc.editor).is_empty(),
        "the document starts with nothing in it",
    );

    s.tool = crate::tools::Tool::Frame;
    s.pointer = Some((100.0, 100.0));
    s.press_canvas();

    let rows = client::tree::rows(&s.doc.editor);
    assert_eq!(rows.len(), 1, "the tool created the first node");
    assert_eq!(rows[0].label, "Frame");
    assert_eq!(
        s.doc.editor.selection().key(),
        Some(rows[0].node),
        "and selected it, so the inspector has something to show",
    );
}

/// The text tool builds a real text node, for the day it can be drawn.
///
/// **Two defects found by clicking rather than by a test.** It was tagged
/// `span`, which `Kind::from_tag` does not recognise, so the rail drew it with
/// the frame glyph while calling it Text; and it had no content. Both are
/// fixed here. The tool itself stays unavailable until the canvas can draw
/// text, which `tools.rs` explains.
#[test]
fn the_text_tool_makes_a_text_layer_with_something_in_it() {
    let mut s = State::default();
    s.doc = client::Live::new(
        client::Editor::new(1),
        sync::NativeSocket::offline(),
        "offline",
    );
    s.insert_frame(1440.0, 900.0);
    // Text is not an available tool yet (there is no text rendering), so the
    // insert is driven directly: what is under test is the node it builds, so
    // that the shape is right the day the renderer can show it.
    s.tool = crate::tools::Tool::Text;
    s.pointer = Some((100.0, 100.0));
    s.insert_here_for_test();

    let node = s.doc.editor.selection().key().expect("a text layer");
    let doc_ = s.doc.editor.document();
    assert_eq!(
        client::tree::Kind::from_tag(doc_.get(node, client::tree::TAG).unwrap_or_default()),
        client::tree::Kind::Text,
        "the rail and the inspector both read the kind off this tag",
    );
    assert_eq!(
        doc_.get(node, doc::jsx::node::key::TEXT),
        Some("Text"),
        "a text layer with no content lays out at zero height",
    );
}

/// D-21's size buttons create a frame at the size they name.
#[test]
fn the_first_frame_lands_at_the_size_its_button_names() {
    for (label, w, h) in crate::screens::editor::FIRST_FRAMES {
        let mut s = State::default();
        s.doc = client::Live::new(
            client::Editor::new(1),
            sync::NativeSocket::offline(),
            "offline",
        );
        s.insert_frame(*w, *h);

        let node = s
            .doc
            .editor
            .selection()
            .key()
            .unwrap_or_else(|| panic!("{label} created nothing"));
        let class = s
            .doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default();
        assert!(
            class.contains(&format!("w-[{}px]", *w as i64))
                && class.contains(&format!("h-[{}px]", *h as i64)),
            "{label} should carry its own size; class was {class:?}",
        );
    }
}

/// A new file's first frame is visible, and fits in the view.
///
/// **Both halves were defects found by clicking, not by a test.** The frame
/// came out `000000` at 0% because every `bg-*` resolves through the
/// document's own `@theme` and a new file has none, so the first frame was an
/// invisible rectangle you could select and could not see. And it was created
/// at 100% in a slot two thirds its width, so only its top-left corner was on
/// screen.
#[test]
fn the_first_frame_is_visible_and_fits_the_slot() {
    let mut s = State::default();
    s.doc = client::Live::new(
        client::Editor::new(1),
        sync::NativeSocket::offline(),
        "offline",
    );
    s.canvas_slot = (936.0, 834.0);
    s.insert_frame(1440.0, 900.0);

    let node = s.doc.editor.selection().key().expect("a frame");
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    let fill = client::paint::fill_with(&s.doc.editor, node, s.active(), &library, &theme);
    assert!(
        fill[3] > 0.5,
        "the frame has an opaque fill; got alpha {}",
        fill[3],
    );

    assert!(
        s.view.zoom < 1.0,
        "a 1440-wide frame in a 936-wide slot zooms out; got {}",
        s.view.zoom,
    );
    // The whole frame is inside the slot at that zoom, with the inset margin.
    let inset = crate::document_scene::INSET;
    assert!(
        1440.0 * s.view.zoom <= 936.0 - inset && 900.0 * s.view.zoom <= 834.0 - inset,
        "the frame fits; zoom {}",
        s.view.zoom,
    );
}
