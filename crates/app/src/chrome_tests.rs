//! The precision chrome, driven the way hands drive it: rulers, guide
//! drags, guide snapping, layout grids, the pixel grid and frame labels.
//!
//! Every gesture here goes through `begin_drag` / `drag_by` / `end_drag`,
//! like `scene_snapping` does: a test that wrote the pose into the state
//! would photograph the feature without proving the gesture produces it.

use crate::State;
use crate::canvas_host::HasView;
use crate::chrome_scene;
use crate::guides::{GUIDES_KEY, LAYOUT_GRID_KEY};

/// A live editor over an empty file with one 400 x 300 frame, at 100% with
/// no pan, which makes slot points and canvas points the same numbers.
fn editor() -> State {
    let mut s = crate::live::fixture::empty_file();
    s.live = true;
    s.insert_frame(400.0, 300.0);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    s.canvas_slot = (936.0, 850.0);
    s
}

/// The key constants are compositions of what `doc` names, not spellings of
/// their own: a drifted literal here would write a property nothing reads.
#[test]
fn the_guide_keys_are_the_props_d103_names() {
    assert_eq!(
        GUIDES_KEY,
        format!("{}{}", doc::jsx::node::key::PROP, doc::chrome::GUIDES_PROP)
    );
    assert_eq!(
        LAYOUT_GRID_KEY,
        format!(
            "{}{}",
            doc::jsx::node::key::PROP,
            doc::chrome::LAYOUT_GRID_PROP
        )
    );
}

#[test]
fn dragging_out_of_the_left_ruler_writes_a_vertical_guide() {
    let mut s = editor();
    let page = s.active_page().expect("a page");

    s.begin_drag(10.0, 300.0);
    assert!(
        matches!(
            s.drag,
            Some(crate::edit::Drag::Guide {
                axis: doc::chrome::Axis::Vertical,
                index: None,
                ..
            })
        ),
        "a press in the left ruler starts a vertical guide: {:?}",
        s.drag
    );
    s.drag_by(290.0, 0.0);
    s.end_drag();

    assert_eq!(
        s.doc.editor.document().get(page, GUIDES_KEY),
        // Slot x 300 at 100% is canvas 300, page 252: the inset is not part
        // of the page's coordinates (D-103).
        Some("\"v252\""),
        "the guide landed as the canonical page-coordinate value"
    );
    // One gesture is one undo step.
    s.undo();
    assert!(s.page_guides().is_empty(), "undo lifts the whole drag");
}

#[test]
fn dragging_out_of_the_top_ruler_writes_a_horizontal_guide() {
    let mut s = editor();
    s.begin_drag(500.0, 5.0);
    s.drag_by(0.0, 123.0);
    s.end_drag();
    assert_eq!(
        s.page_guides(),
        vec![doc::chrome::Guide {
            axis: doc::chrome::Axis::Horizontal,
            at: 80, // slot y 128, canvas 128, page 80
        }]
    );
}

#[test]
fn releasing_over_the_ruler_creates_nothing() {
    let mut s = editor();
    let page = s.active_page().expect("a page");
    s.begin_drag(10.0, 300.0);
    s.drag_by(2.0, 0.0); // still inside the strip
    s.end_drag();
    assert_eq!(
        s.doc.editor.document().get(page, GUIDES_KEY),
        None,
        "a press released over the ruler writes nothing at all"
    );
}

#[test]
fn dragging_a_guide_back_to_the_ruler_deletes_it() {
    let mut s = editor();
    let page = s.active_page().expect("a page");
    let _ = s.doc.run(client::Command::Set {
        node: page,
        key: GUIDES_KEY.to_owned(),
        value: doc::jsx::quote("v252"),
    });

    // Grab it where it is drawn: page 252 is canvas and slot 300.
    s.begin_drag(300.0, 400.0);
    assert!(
        matches!(
            s.drag,
            Some(crate::edit::Drag::Guide {
                index: Some(0),
                delete: false,
                ..
            })
        ),
        "the press picked the stored guide up: {:?}",
        s.drag
    );
    s.drag_by(-295.0, 0.0);
    s.end_drag();
    assert!(
        s.page_guides().is_empty(),
        "back over the ruler deletes the guide"
    );
}

#[test]
fn moving_a_guide_rewrites_its_position() {
    let mut s = editor();
    let page = s.active_page().expect("a page");
    let _ = s.doc.run(client::Command::Set {
        node: page,
        key: GUIDES_KEY.to_owned(),
        value: doc::jsx::quote("v252 h80"),
    });
    s.begin_drag(300.0, 400.0);
    s.drag_by(40.0, 0.0);
    s.end_drag();
    assert_eq!(
        s.doc.editor.document().get(page, GUIDES_KEY),
        Some("\"v292 h80\""),
        "the moved guide rewrote, the other survived"
    );
}

/// The whole point of a guide: a resize snaps to it.
#[test]
fn a_resize_snaps_to_a_guide() {
    let mut s = editor();
    let page = s.active_page().expect("a page");
    let _ = s.doc.run(client::Command::Set {
        node: page,
        key: GUIDES_KEY.to_owned(),
        value: doc::jsx::quote("v410"),
    });

    // The frame sits at page 0,0: its right-mid handle is at canvas 448.
    let rect = s.selection_rect().expect("the frame is selected");
    s.begin_drag(rect.0 + rect.2, rect.1 + rect.3 / 2.0);
    s.drag_by(6.0, 0.0);
    assert_eq!(
        s.guides.0,
        Some(410.0),
        "the snap line says the width caught the guide"
    );
    s.end_drag();
    let node = s.doc.editor.selection().key().expect("still selected");
    let class = s
        .doc
        .editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default();
    assert!(
        class.contains("w-[410px]"),
        "the written width is the guide's: {class}"
    );
}

#[test]
fn the_scene_draws_rulers_and_guides() {
    let mut s = editor();
    let page = s.active_page().expect("a page");
    let _ = s.doc.run(client::Command::Set {
        node: page,
        key: GUIDES_KEY.to_owned(),
        value: doc::jsx::quote("v252"),
    });
    let scene = s.build_scene(true);
    let guides = scene
        .nodes()
        .iter()
        .filter(|n| n.fill == chrome_scene::GUIDE_INK)
        .count();
    assert_eq!(guides, 1, "one stored guide is one hairline");
    let panel = chrome_scene::Ink::of(&ui::tokens::Palette::new(true)).panel;
    let strips = scene
        .nodes()
        .iter()
        .filter(|n| n.fill == panel && n.glyph.is_none())
        .count();
    assert!(strips >= 2, "both ruler strips are in the scene: {strips}");
    assert!(
        scene.nodes().iter().any(|n| n.glyph.is_some()),
        "the rulers carry numbers and the labels carry names"
    );
}

#[test]
fn a_guide_drag_redraws_as_it_moves() {
    let mut s = editor();
    s.begin_drag(10.0, 300.0);
    s.drag_by(200.0, 0.0);
    let first = s.scene_generation();
    s.drag_by(240.0, 0.0);
    assert_ne!(
        first,
        s.scene_generation(),
        "the preview line moves every frame of the drag"
    );
}

/// The chrome is screen-anchored, so the live scene depends on the view.
#[test]
fn a_pan_or_zoom_rebuilds_the_live_scene() {
    let mut s = editor();
    let rested = s.scene_generation();
    s.view.pan[0] += 64.0;
    let panned = s.scene_generation();
    assert_ne!(rested, panned, "the rulers' content moved");
    s.view.zoom = 2.0;
    assert_ne!(panned, s.scene_generation(), "and a zoom resizes the ticks");
}

#[test]
fn the_pixel_grid_appears_at_the_threshold_and_toggles() {
    let mut s = editor();
    let lattice = |s: &State| {
        s.build_scene(true)
            .nodes()
            .iter()
            .filter(|n| n.fill == chrome_scene::PIXEL_GRID_INK)
            .count()
    };
    s.view.zoom = chrome_scene::PIXEL_GRID_ZOOM - 0.5;
    assert_eq!(lattice(&s), 0, "below the threshold there is no lattice");
    s.view.zoom = chrome_scene::PIXEL_GRID_ZOOM;
    assert!(lattice(&s) > 0, "at 800% the page pixels line up");
    crate::input::run_edit(&mut s, crate::keys::Edit::TogglePixelGrid);
    assert_eq!(lattice(&s), 0, "the chord puts it away");
}

#[test]
fn a_layout_grid_draws_its_columns_and_toggles() {
    let mut s = editor();
    let frame = s.doc.editor.selection().key().expect("the frame");
    let _ = s.doc.run(client::Command::Set {
        node: frame,
        key: LAYOUT_GRID_KEY.to_owned(),
        value: doc::jsx::quote("cols:3 gutter:10 margin:20 color:#2563EB33"),
    });
    // The value-pin: the parsed colour, straight from the grammar.
    let ink = [
        f32::from(0x25u8) / 255.0,
        f32::from(0x63u8) / 255.0,
        f32::from(0xEBu8) / 255.0,
        f32::from(0x33u8) / 255.0,
    ];
    let columns = |s: &State| {
        s.build_scene(true)
            .nodes()
            .iter()
            .filter(|n| n.fill == ink)
            .count()
    };
    assert_eq!(columns(&s), 3, "three columns, in the grid's own colour");
    crate::input::run_edit(&mut s, crate::keys::Edit::ToggleLayoutGrids);
    assert_eq!(columns(&s), 0, "the chord hides every grid overlay");
    crate::input::run_edit(&mut s, crate::keys::Edit::ToggleLayoutGrids);
    assert_eq!(columns(&s), 3, "and brings them back");
}

#[test]
fn the_toggle_chords_resolve_from_the_table() {
    use rune::{Key, KeyEvent, Mods};
    let ctrl_g = KeyEvent {
        key: Key::Text("g".into()),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    };
    assert_eq!(
        crate::keys::editing(&ctrl_g),
        Some(crate::keys::Edit::ToggleLayoutGrids)
    );
    let cmd_quote = KeyEvent {
        key: Key::Command('\''),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    assert_eq!(
        crate::keys::editing(&cmd_quote),
        Some(crate::keys::Edit::TogglePixelGrid)
    );
}

/// The inspector's writes, driven as the panel drives them: each one reads
/// the list, edits it, and writes the canonical value back whole.
#[test]
fn the_layout_grid_controls_write_the_canonical_property() {
    let mut s = editor();
    let frame = s.doc.editor.selection().key().expect("the frame");
    let value = |s: &State| {
        s.doc
            .editor
            .document()
            .get(frame, LAYOUT_GRID_KEY)
            .map(ToOwned::to_owned)
    };

    s.add_layout_grid(doc::chrome::GridKind::Columns(12));
    assert_eq!(
        value(&s).as_deref(),
        Some("\"cols:12 gutter:20 margin:0 color:#FF00001A\""),
        "a fresh grid lands with the documented defaults"
    );
    assert_eq!(s.grid_open, Some(0), "and its row opens");

    s.set_grid_part(0, crate::layout_grid::GridPart::Gutter, 24.0);
    s.set_grid_part(0, crate::layout_grid::GridPart::Count, 6.0);
    assert_eq!(
        value(&s).as_deref(),
        Some("\"cols:6 gutter:24 margin:0 color:#FF00001A\"")
    );
    // A scrub past the clamp writes the clamp, not an error.
    s.set_grid_part(0, crate::layout_grid::GridPart::Count, 9999.0);
    assert!(value(&s).expect("set").contains("cols:100"));

    s.cycle_grid_colour(0);
    assert!(
        value(&s).expect("set").contains("color:#2563EB1A"),
        "the swatch steps the preset ring: {:?}",
        value(&s)
    );

    s.remove_layout_grid(0);
    assert_eq!(
        value(&s).as_deref(),
        Some("\"\""),
        "removing the last grid leaves the empty value"
    );
    // Consecutive writes to one property coalesce like typing does
    // (`History::coalesce_into_last`), so one undo returns to before the
    // whole run of tuning rather than stepping through every scrub.
    s.undo();
    assert!(
        s.node_grids(frame).is_empty(),
        "undo lifts the coalesced run of grid writes"
    );
}

#[test]
fn every_top_level_frame_gets_a_label_with_its_breakpoint() {
    let s = editor();
    let page = s.active_page().expect("a page");
    let rects = crate::document_scene::rects(&s.doc.editor, page, s.active());
    let labels = chrome_scene::label_boxes(&s.doc.editor, page, &rects, s.view.zoom);
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].name, "Frame");
    assert_eq!(labels[0].chip, "Mobile \u{00B7} 400");
    // Above the frame, never over it: the frame's top is canvas 48.
    assert!(
        labels[0].rect[1] + labels[0].rect[3] <= 48.0,
        "the label sits above the frame: {:?}",
        labels[0].rect
    );
}

#[test]
fn clicking_a_frame_label_selects_the_frame() {
    let mut s = editor();
    let frame = s.doc.editor.selection().key().expect("the frame");
    s.doc.editor.selection_mut().clear();

    // Inside the label row, above the frame's own box.
    s.pointer = Some((52.0, 38.0));
    s.select_at_pointer();
    assert_eq!(
        s.doc.editor.selection().key(),
        Some(frame),
        "the label is the frame, for a click"
    );
}
