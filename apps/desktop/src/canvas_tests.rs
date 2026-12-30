//! The canvas and the tools: selecting by pointer, and creating nodes.
//!
//! Split from `live_tests.rs` at the 800-line cap. The seam is the one these
//! tests share: every one of them is about *the pointer and the tools*, and
//! every one exists because clicking through the built app found something a
//! green suite had not.

use super::*;
pub(super) use crate::live::fixture::empty_file;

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
    let mut atlas = typeset::atlas::Atlas::new();
    let scene = crate::document_scene::scene(
        &s.doc.editor,
        s.active_page().expect("a page"),
        active,
        [0.0, 0.0, 0.0, 0.0],
        &mut atlas,
        crate::document_scene::Overlay::default(),
    );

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
    let mut s = empty_file();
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

/// D-21's size buttons create a frame at the size they name.
#[test]
fn the_first_frame_lands_at_the_size_its_button_names() {
    for (label, w, h) in crate::screens::editor::FIRST_FRAMES {
        let mut s = empty_file();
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
    let mut s = empty_file();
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

/// The text tool builds a real text node, for the day it can be drawn.
///
/// **Two defects found by clicking rather than by a test.** It was tagged
/// `span`, which `Kind::from_tag` does not recognise, so the rail drew it with
/// the frame glyph while calling it Text; and it had no content. Both are
/// fixed here. The tool itself stays unavailable until the canvas can draw
/// text, which `tools.rs` explains.
#[test]
fn the_text_tool_makes_a_text_layer_with_something_in_it() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    // Text is not an available tool yet (there is no text rendering), so the
    // insert is driven directly: what is under test is the node it builds, so
    // that the shape is right the day the renderer can show it.
    s.tool = crate::tools::Tool::Text;
    s.pointer = Some((100.0, 100.0));
    s.insert_here();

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

/// Every inspector field that reads a layout value can change it.
///
/// **The defect this guards is a panel that renders and does nothing.** The
/// whole inspector was a read-only view of real values: it looked like six
/// controls and was six labels, and clicking any of them did nothing at all.
/// This drives each field the way a press does and asserts the document moved.
#[test]
fn every_layout_field_changes_the_document_when_pressed() {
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

        assert_ne!(
            before, after,
            "pressing {field:?} left the class string untouched",
        );
    }
}

/// Pressing a theme swatch changes that variable, not another one.
#[test]
fn a_theme_swatch_changes_its_own_token() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let theme = crate::document::theme(&s.doc.editor);
    let token = theme
        .names(doc::theme::Namespace::Color)
        .first()
        .map(|n| (*n).to_owned())
        .expect("the seed has colour tokens");
    let others: Vec<(String, String)> = theme
        .tokens()
        .iter()
        // Colours only: `tokens()` spans every namespace, and comparing a
        // spacing token against a colour one is how this test first failed.
        .filter(|(ns, name, _)| *ns == doc::theme::Namespace::Color && *name != token)
        .map(|(_, name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    let before = theme
        .get(doc::theme::Namespace::Color, &token)
        .unwrap_or_default()
        .to_owned();

    s.cycle_token(&token);

    let after_theme = crate::document::theme(&s.doc.editor);
    assert_ne!(
        before,
        after_theme
            .get(doc::theme::Namespace::Color, &token)
            .unwrap_or_default(),
        "the swatch changed its own token",
    );
    for (name, was) in others {
        assert_eq!(
            after_theme.get(doc::theme::Namespace::Color, &name),
            Some(was.as_str()),
            "{name} should not have moved",
        );
    }
}

/// The rail's control hides the rail.
#[test]
fn the_rail_header_control_collapses_the_rail() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    assert!(s.rail_open, "the rail starts open");
    s.toggle_rail();
    assert!(!s.rail_open, "and the header's control closes it");
}

/// Zooming keeps whatever is under the pointer under the pointer.
///
/// **The property that makes a viewport aimable.** Zooming about the centre
/// instead moves what you were looking at out from under your own cursor.
#[test]
fn zooming_holds_the_point_under_the_pointer() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    s.view.zoom = 1.0;
    s.view.pan = [100.0, 50.0];

    let (px, py) = (300.0_f32, 200.0_f32);
    let before = (
        s.view.pan[0] + px / s.view.zoom,
        s.view.pan[1] + py / s.view.zoom,
    );
    for ticks in [3.0, -7.0, 1.0] {
        s.zoom_at(ticks, px, py);
        let after = (
            s.view.pan[0] + px / s.view.zoom,
            s.view.pan[1] + py / s.view.zoom,
        );
        assert!(
            (after.0 - before.0).abs() < 0.01 && (after.1 - before.1).abs() < 0.01,
            "after {ticks} ticks the point moved from {before:?} to {after:?}",
        );
    }
}

/// Zoom to fit puts the whole page in the slot.
#[test]
fn zoom_to_fit_puts_everything_in_the_slot() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    s.canvas_slot = (936.0, 834.0);
    s.view.zoom = 8.0;
    s.zoom_to_fit();
    assert!(
        s.view.zoom <= 1.0 && s.view.zoom > 0.0,
        "fitting zooms out, never in past 100%; got {}",
        s.view.zoom,
    );
}

/// Folding a layer hides its subtree, and only its subtree.
///
/// **Hidden by ancestry, not by depth.** Skipping rows while the next is
/// deeper looks right and breaks as soon as two folded siblings sit together.
#[test]
fn folding_a_layer_hides_exactly_its_own_subtree() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);

    let all = client::tree::rows(&s.doc.editor);
    let parent = all
        .iter()
        .find(|r| r.expandable && r.depth > 0)
        .expect("a layer with children");
    // Its subtree is every following row deeper than it, up to the next row at
    // its own depth or shallower.
    let at = all.iter().position(|r| r.node == parent.node).unwrap();
    let subtree = all[at + 1..]
        .iter()
        .take_while(|r| r.depth > parent.depth)
        .count();
    assert!(subtree > 0, "the fixture's parent has children");

    let before = s.visible_rows().len();
    s.toggle_layer(parent.node);
    let after = s.visible_rows().len();
    assert_eq!(
        before - after,
        subtree,
        "folding hid {} rows, not the {subtree} in its subtree",
        before - after,
    );
    assert!(
        s.visible_rows().iter().any(|r| r.node == parent.node),
        "the folded row itself stays",
    );

    s.toggle_layer(parent.node);
    assert_eq!(s.visible_rows().len(), before, "unfolding restores them");
}

/// Selecting by row index follows what is on screen, not the whole tree.
#[test]
fn selecting_a_row_follows_the_visible_tree() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let parent = client::tree::rows(&s.doc.editor)
        .into_iter()
        .find(|r| r.expandable && r.depth > 0)
        .expect("a layer with children");
    s.toggle_layer(parent.node);

    let visible = s.visible_rows();
    let last = visible.len() - 1;
    s.select_visible(last);
    assert_eq!(
        s.doc.editor.selection().key(),
        Some(visible[last].node),
        "the last visible row is what the last row selects",
    );
}

/// Closing the file leaves the dashboard with nothing open.
#[test]
fn closing_the_tab_closes_the_file() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    s.file = Some(crate::api::FileRow {
        id: "f1".to_owned(),
        name: "Open".to_owned(),
        project: None,
        updated_at: 0,
    });
    s.live = true;
    s.place = crate::Place::Editor;

    s.close_file();

    assert!(s.file.is_none(), "no file is open");
    assert!(!s.live, "and the editor is not showing");
    assert_eq!(s.place, crate::Place::Dashboard);
}

/// A text node puts glyphs on the canvas.
///
/// **The end of the chain this whole piece exists for.** Measurement said a
/// text node is 80 by 19; the rasterizer turned outlines into coverage; the
/// atlas packed them; and this asserts the scene actually emits one quad per
/// inked character, inside the box the layout gave it. Any link broken and
/// there is nothing on the canvas, which is where this started.
#[test]
fn a_text_node_becomes_glyph_quads_inside_its_box() {
    let mut s = empty_file();
    s.insert_frame(1440.0, 900.0);
    let frame = s.doc.editor.selection().key().expect("a frame");

    let applied = s
        .doc
        .run(client::Command::Insert {
            parent: frame,
            place: client::Place::Last,
            props: vec![
                (client::tree::NAME.to_string(), "Text".to_owned()),
                (
                    client::tree::TAG.to_string(),
                    doc::jsx::node::TEXT_TAG.to_owned(),
                ),
                (client::layout::CLASS.to_string(), "text-base".to_owned()),
                (doc::jsx::node::key::TEXT.to_string(), "Hi".to_owned()),
            ],
        })
        .expect("a text node");
    let text = applied
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("an insert makes a node");

    let mut atlas = typeset::atlas::Atlas::new();
    let scene = crate::document_scene::scene(
        &s.doc.editor,
        s.active_page().expect("a page"),
        s.active(),
        [0.0; 4],
        &mut atlas,
        crate::document_scene::Overlay::default(),
    );

    let glyphs: Vec<&canvas::Node> = scene.nodes().iter().filter(|n| n.glyph.is_some()).collect();
    assert_eq!(glyphs.len(), 2, "one quad per inked character of \"Hi\"");
    assert!(atlas.revision() >= 2, "and the atlas holds them: {atlas:?}",);

    // Every quad sits inside the text node's own box, which is what proves the
    // baseline and the pen are right rather than merely producing output.
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let box_ = client::layout::solve_with(
        &s.doc.editor,
        page,
        client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
        s.active(),
        &library,
        &theme,
    )
    .into_iter()
    .find(|r| r.node == text)
    .expect("the text node is in the solve");
    let inset = crate::document_scene::INSET;
    for g in &glyphs {
        let (x, y, w, h) = (g.rect[0], g.rect[1], g.rect[2], g.rect[3]);
        assert!(
            x >= box_.x + inset - 2.0 && x + w <= box_.x + inset + box_.w + 2.0,
            "glyph {g:?} is inside its box horizontally ({box_:?})",
        );
        assert!(
            y >= box_.y + inset - 2.0 && y + h <= box_.y + inset + box_.h + 2.0,
            "glyph {g:?} sits on the baseline inside its box ({box_:?})",
        );
    }

    // The two glyphs do not sit on top of one another: the pen advanced.
    assert!(
        (glyphs[0].rect[0] - glyphs[1].rect[0]).abs() > 1.0,
        "the pen advanced between characters",
    );
}

/// Changing the selection redraws the canvas.
///
/// **The bug this guards made selection look inert.** `scene_generation`
/// counted edits alone, so clicking a node changed the rail and the inspector
/// and left the canvas showing no ring and no handles: they appeared only when
/// an edit happened to rebuild for another reason.
#[test]
fn selecting_a_node_moves_the_scene_generation() {
    use crate::canvas_host::HasView;

    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let rows = client::tree::rows(&s.doc.editor);
    let (a, b) = (rows[0].node, rows[1].node);

    s.doc.editor.selection_mut().select(a);
    let first = s.scene_generation();
    s.doc.editor.selection_mut().select(b);
    let second = s.scene_generation();
    assert_ne!(first, second, "a different node is a different scene");

    s.doc.editor.selection_mut().add(a);
    let third = s.scene_generation();
    assert_ne!(second, third, "and so is a larger selection");

    s.doc.editor.selection_mut().clear();
    let empty = s.scene_generation();
    assert_ne!(third, empty, "and so is none at all");
}

/// Sweeping a marquee redraws it.
#[test]
fn a_marquee_moves_the_scene_generation_as_it_sweeps() {
    use crate::canvas_host::HasView;

    let mut s = crate::live::fixture::empty_file();
    s.live = true;
    s.insert_frame(1440.0, 900.0);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];

    s.begin_drag(-500.0, -500.0);
    s.pointer = Some((10.0, 10.0));
    let first = s.scene_generation();
    s.pointer = Some((200.0, 200.0));
    let second = s.scene_generation();
    assert_ne!(
        first, second,
        "the rectangle changes every frame of a sweep, so the scene must too",
    );
}

/// D-35's chips resize the previewed frame to the chip's device width, and
/// the breakpoint in force follows from that width rather than from the chip.
#[test]
fn a_breakpoint_chip_resizes_the_previewed_frame() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);

    s.choose_breakpoint(1);
    let class = s
        .doc
        .editor
        .document()
        .get(frame, client::layout::CLASS)
        .expect("a class");
    assert!(class.contains("w-[768px]"), "md resizes to 768: {class}");

    // The readout lights the chip the width now falls into.
    assert_eq!(crate::document_scene::breakpoint_of(768.0), 1);

    // With nothing selected, the page's only frame is the one previewed.
    s.doc.editor.selection_mut().clear();
    if s.doc.editor.children(page).len() == 1 {
        s.choose_breakpoint(0);
        let class = s
            .doc
            .editor
            .document()
            .get(frame, client::layout::CLASS)
            .expect("a class");
        assert!(class.contains("w-[390px]"), "sm resizes to 390: {class}");
    }
}

/// D-36: the switcher appears only when the page has a state to preview,
/// and choosing one changes what the selection resolves to.
#[test]
fn the_state_switcher_previews_hover() {
    use doc::resolve::Preview;
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let p = ui::tokens::Palette::DARK;
    // The seed has no interaction variants, so there is nothing to switch.
    assert!(
        crate::breakpoint::state_switcher(&s, p).is_none(),
        "no states, no pill",
    );

    crate::live_scenes::scene_state(&mut s);
    assert!(
        crate::breakpoint::state_switcher(&s, p).is_some(),
        "a hover class brings the pill up",
    );
    assert_eq!(s.preview, Preview::Hover);

    let node = s.doc.editor.selection().key().expect("the posed node");
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    let hovered =
        client::paint::fill_with(&s.doc.editor, node, s.selection_active(), &library, &theme);
    s.preview = Preview::Default;
    let rest =
        client::paint::fill_with(&s.doc.editor, node, s.selection_active(), &library, &theme);
    assert_ne!(hovered, rest, "hover resolves a different fill");
}

/// D-37: the Code tab prints the printer's output for the selection, and
/// says what to select when nothing is.
#[test]
fn the_jsx_panel_shows_the_selection_source() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let p = ui::tokens::Palette::DARK;
    assert!(
        s.doc.editor.selection().key().is_some(),
        "the live scene selects something",
    );
    let full = crate::screens::jsx_panel::code_mode(&s, p);
    assert!(full.len() > 1, "a selection fills the Code tab");

    let node = s.doc.editor.selection().key().expect("selection");
    let source = client::component::jsx_of(&s.doc.editor, node);
    assert!(
        source.contains("className="),
        "the seed's layers carry classes: {source}",
    );

    s.doc.editor.selection_mut().clear();
    assert_eq!(
        crate::screens::jsx_panel::code_mode(&s, p).len(),
        1,
        "no selection leaves only the hint",
    );
}

/// D-57/D-58: the right-click routes by what is under the pointer — a node
/// gets the layer menu, empty canvas gets the canvas menu.
#[test]
fn a_right_click_routes_by_what_it_lands_on() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let page = s.active_page().expect("a page");
    let frame = s.doc.editor.children(page)[0];
    let rects = crate::document_scene::rects(&s.doc.editor, page, s.active());
    let own = rects.iter().find(|r| r.node == frame).expect("solved");

    // A point inside the frame, back through the viewport transform. The
    // canvas draws the document inset from its own origin, so the probe
    // rides the same offset the hit test applies.
    let inset = crate::document_scene::INSET;
    let inside = (
        (own.x + inset + 4.0 - s.view.pan[0]) * s.view.zoom,
        (own.y + inset + 4.0 - s.view.pan[1]) * s.view.zoom,
    );
    assert!(
        crate::context_menu::target_at(&s, inside.0, inside.1).is_some(),
        "over a node, the layer menu",
    );
    // Far outside every rect: the canvas menu.
    let outside = (
        (own.x + own.w + 4000.0 - s.view.pan[0]) * s.view.zoom,
        (own.y - s.view.pan[1]) * s.view.zoom,
    );
    assert_eq!(
        crate::context_menu::target_at(&s, outside.0, outside.1),
        None,
        "over nothing, the canvas menu",
    );
}
