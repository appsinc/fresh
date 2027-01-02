//! Scenes that pose the live editor: a drag in flight, a snap, a rename, the
//! shortcuts sheet, two pages, the components library.
//!
//! Split from `scenes.rs` at the 800-line cap. **Every one of these drives the
//! same calls a person's hands would**, rather than writing the pose into the
//! state: a scene that set `Drag::Move` itself would photograph the insertion
//! line without proving the gesture produces it.

use crate::State;
use crate::scenes::scene_live;

/// Scene setup: the components panel, with a component made from a layer.
///
/// **D-26's first half, which is the half that did not exist.** The document
/// could already carry components and resolve instances of them; nothing could
/// turn a subtree a designer had drawn into one.
pub(crate) fn scene_components(s: &mut State) {
    scene_live(s);
    // A frame with layers in it, not the instance the seed selects: making a
    // component out of an instance produces a wrapper with nothing in it,
    // which is a true but useless picture of the panel.
    if let Some(frame) = crate::document::page(&s.doc.editor)
        .map(|page| s.doc.editor.children(page))
        .and_then(|layers| layers.first().copied())
        .map(|page_frame| s.doc.editor.children(page_frame))
        .and_then(|children| {
            children
                .into_iter()
                .find(|node| s.doc.editor.children(*node).len() > 1)
        })
    {
        s.doc.editor.selection_mut().select(frame);
    }
    s.make_component();
    s.rail_tab = crate::RailTab::Components;
}

/// Scene setup: a document with two pages, showing the second.
///
/// **D-25's list, with a document behind it.** It was one dimmed row for as
/// long as the editor existed, because the model had no page in it (D-100).
pub(crate) fn scene_pages(s: &mut State) {
    scene_live(s);
    if let Some(first) = s.active_page() {
        let _ = s
            .doc
            .run(client::page::rename(first, "Desktop"))
            .map(|applied| s.agent.record(&applied.ops));
    }
    s.new_page();
    s.insert_frame(390.0, 844.0);
    if let Some(page) = s.active_page() {
        let _ = s
            .doc
            .run(client::page::rename(page, "Mobile"))
            .map(|applied| s.agent.record(&applied.ops));
    }
}

/// Scene setup: the shortcuts sheet, over the editor.
///
/// **The editor's half of it is the half that was unreachable.** `⌘/` was
/// resolved inside the dashboard's own table, which the key handler consults
/// only on the dashboard, so the one binding somebody reaches for when they
/// are lost did nothing where the keys actually are.
pub(crate) fn scene_shortcuts(s: &mut State) {
    scene_live(s);
    s.shortcuts_open = true;
}

/// Scene setup: a layer being renamed in place, in the rail and the header.
///
/// Driven through `rename_visible`, which is what a double-click on a row
/// calls: a scene that set `renaming` itself would photograph the field
/// without proving a double-click opens it.
pub(crate) fn scene_renaming(s: &mut State) {
    scene_live(s);
    s.rename_visible(2);
}

/// Scene setup: a resize that has caught a sibling's edge, with its guide.
///
/// Driven through `begin_drag` and `drag_by`, like the drag scene: the snap
/// has to be the one the gesture produces, not one written into the state.
pub(crate) fn scene_snapping(s: &mut State) {
    scene_live(s);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    s.canvas_slot = (936.0, 850.0);

    // A node sharing a left edge with a wider sibling, which is the pair a
    // width snap needs: its right edge has somewhere to land. Picked by shape
    // rather than by name, because the seed is a real document and a name
    // would break the moment it changed.
    let Some(page) = s.active_page() else {
        return;
    };
    let rects = crate::document_scene::rects(&s.doc.editor, page, s.active());
    let Some((node, gap)) = rects.iter().find_map(|rect| {
        let (parent, _) = s.doc.editor.document().placement(rect.node)?;
        let widest = s
            .doc
            .editor
            .children(parent)
            .into_iter()
            .filter(|child| *child != rect.node)
            .filter_map(|child| rects.iter().find(|r| r.node == child))
            .filter(|other| (other.x - rect.x).abs() < 1.0)
            .map(|other| other.w)
            .fold(0.0_f32, f32::max);
        (widest > rect.w + 8.0).then_some((rect.node, widest - rect.w))
    }) else {
        return;
    };

    s.doc.editor.selection_mut().select(node);
    let Some(rect) = s.selection_rect() else {
        return;
    };
    // Stop four points short of the sibling's edge, so the snap closes the gap.
    s.begin_drag(rect.0 + rect.2, rect.1 + rect.3 / 2.0);
    s.drag_by(gap - 4.0, 0.0);
}

/// Scene setup: a node mid-drag, with the line that says where it will land.
///
/// **Driven through the same three calls the canvas handlers make**, not by
/// writing a drag into the state: a scene that set `Drag::Move` itself would
/// photograph the line without proving the gesture produces it. The press
/// point and the pointer are the real ones, in slot points.
pub(crate) fn scene_dragging(s: &mut State) {
    scene_live(s);
    s.view.zoom = 1.0;
    s.view.pan = [0.0, 0.0];
    s.canvas_slot = (936.0, 850.0);

    // The button the seed selects, and the top edge of the panel above it.
    let Some(node) = s.doc.editor.selection().key() else {
        return;
    };
    let Some(page) = s.active_page() else {
        return;
    };
    let rects = crate::document_scene::rects(&s.doc.editor, page, s.active());
    let Some(from) = rects.iter().find(|r| r.node == node).copied() else {
        return;
    };
    let inset = crate::document_scene::INSET;
    let press = (from.x + inset + from.w / 2.0, from.y + inset + from.h / 2.0);
    // The sibling above it, aimed at its top edge so the drop is "before".
    let Some(above) = s
        .doc
        .editor
        .document()
        .placement(node)
        .map(|(parent, _)| parent)
        .map(|parent| s.doc.editor.children(parent))
        .and_then(|siblings| {
            let at = siblings.iter().position(|child| *child == node)?;
            siblings.get(at.checked_sub(1)?).copied()
        })
        .and_then(|sibling| rects.iter().find(|r| r.node == sibling).copied())
    else {
        return;
    };
    let target = (above.x + inset + above.w / 2.0, above.y + inset + 6.0);

    s.pointer = Some(press);
    s.begin_drag(press.0, press.1);
    s.drag_by(target.0 - press.0, target.1 - press.1);
}

/// Scene setup: an image fill selected, with its editor open on the Crop
/// grid (0045).
///
/// Driven through the tool's own path: the bytes go through
/// `insert_image_bytes` (so the capture proves the place, the decode and
/// the insert), then the Fit well's Crop and one grid press, exactly what
/// a hand would do. The store points at a scratch directory so a capture
/// never writes into the person's real cache.
pub(crate) fn scene_image(s: &mut State) {
    scene_live(s);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir = std::env::temp_dir().join(format!("fresh-scene-image-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        s.assets = crate::assets::Assets::at(Some(dir));
    }
    #[cfg(target_arch = "wasm32")]
    {
        s.assets = crate::assets::Assets::at(None);
    }

    // A tiny two-band png generated on the spot: enough texels to see the
    // crop move, no fixture file to rot.
    let (w, h) = (320_u32, 200_u32);
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for _ in 0..w {
            if y < h / 2 {
                pixels.extend_from_slice(&[0x25, 0x63, 0xEB, 0xFF]);
            } else {
                pixels.extend_from_slice(&[0xD9, 0xD9, 0xD9, 0xFF]);
            }
        }
    }
    let png = canvas::image::Image {
        width: w,
        height: h,
        pixels,
    }
    .to_png();

    // Into the artboard, not beside it: the seed selects a Button instance,
    // which takes no children, and the page fallback poses the image on the
    // dark canvas.
    if let Some(frame) = crate::document::page(&s.doc.editor)
        .map(|page| s.doc.editor.children(page))
        .and_then(|layers| layers.first().copied())
    {
        s.doc.editor.selection_mut().select(frame);
    }
    s.insert_image_bytes(png, "image/png");
    s.image_open = true;
    s.choose_image_fit("crop");
    s.set_image_position("top-left");
}

/// Scene setup: the Theme panel, with a variable's editor open.
///
/// **D-27, with a document behind it**: the sections are the theme node's own
/// namespaces, the counts are real references, and the open card is the same
/// editor Enter commits.
pub(crate) fn scene_theme(s: &mut State) {
    scene_live(s);
    s.rail_tab = crate::RailTab::Theme;
    s.open_token(doc::theme::Namespace::Color, "brand");
}

/// Scene setup: search in file, with a term that matches all three groups.
pub(crate) fn scene_search(s: &mut State) {
    scene_live(s);
    s.open_search();
    s.find_field.text = "button".to_owned();
}

/// Scene setup: the Typography section, on a styled text node.
///
/// Driven through `set_type`, so the capture proves the writes and the merge
/// rather than a posed class string.
pub(crate) fn scene_typography(s: &mut State) {
    scene_live(s);
    // Into the artboard, not beside it: the seed selects a Button instance,
    // which takes no children, and the fallback is the page — where ink on
    // the dark canvas is a correct and unreadable pose.
    if let Some(frame) = crate::document::page(&s.doc.editor)
        .map(|page| s.doc.editor.children(page))
        .and_then(|layers| layers.first().copied())
    {
        s.doc.editor.selection_mut().select(frame);
    }
    s.choose_tool(crate::tools::Tool::Text);
    s.insert_here();
    // The Text tool opens the in-place editor, and an editing node draws
    // the overlay instead of its glyphs — which a snap cannot place
    // without a measured surface, so the capture showed an empty box.
    // This scene is the resting selected state, not the editing one.
    s.end_text_edit();
    if let Some(node) = s.doc.editor.selection().key() {
        let _ = s.doc.run(client::Command::Set {
            node,
            key: doc::jsx::node::key::TEXT.to_string(),
            value: "Order summary".to_owned(),
        });
    }
    s.set_type("text-2xl");
    s.set_type("font-semibold");
    s.set_type("text-center");
}

/// Scene setup: one layer hidden, one locked, with their rows saying so.
pub(crate) fn scene_hidden(s: &mut State) {
    scene_live(s);
    let rows = s.visible_rows();
    if let Some(first) = rows.first().map(|row| row.node) {
        s.toggle_locked(first);
    }
    if let Some(text) = rows.iter().find(|row| row.kind == client::tree::Kind::Text) {
        let node = text.node;
        s.toggle_hidden(node);
    }
}

/// Scene setup: a stroked node, unselected so the stroke itself shows.
pub(crate) fn scene_stroke(s: &mut State) {
    scene_live(s);
    // Ink on the brand-filled button: a brand stroke on a brand fill is a
    // correct pose nobody can see.
    s.set_stroke_token("ink");
    s.doc.editor.selection_mut().clear();
}

/// D-35 — the previewed frame at `md`, with a breakpoint variant in force.
///
/// The seed's first frame gets `md:bg-ink` and the md chip's width, so the
/// capture shows all three facts at once: the chip lit, the width in the
/// status strip, and a fill the base classes alone would not produce.
pub(crate) fn scene_breakpoint(s: &mut State) {
    crate::scenes::scene_live(s);
    let Some(page) = s.active_page() else {
        return;
    };
    let Some(frame) = s.doc.editor.children(page).first().copied() else {
        return;
    };
    let class = s
        .doc
        .editor
        .document()
        .get(frame, client::layout::CLASS)
        .unwrap_or_default()
        .to_owned();
    let _ = s.doc.run(client::Command::Set {
        node: frame,
        key: client::layout::CLASS.to_string(),
        value: format!("{class} md:bg-ink"),
    });
    s.doc.editor.selection_mut().select(frame);
    s.choose_breakpoint(1);
}

/// D-36 — the canvas previewing Hover, with the switcher pill up.
///
/// The seed's button gets a `hover:` fill, so the capture shows the pill,
/// the lit chip, and a paint the default state would not produce.
pub(crate) fn scene_state(s: &mut State) {
    crate::scenes::scene_live(s);
    let Some(page) = s.active_page() else {
        return;
    };
    let Some((node, class)) = (|| {
        let doc = s.doc.editor.document();
        let mut stack = vec![page];
        while let Some(node) = stack.pop() {
            if let Some(class) = doc.get(node, client::layout::CLASS)
                && class.contains("bg-")
                && doc
                    .placement(node)
                    .is_some_and(|(parent, _)| parent != page)
            {
                return Some((node, class.to_owned()));
            }
            stack.extend(s.doc.editor.children(node));
        }
        None
    })() else {
        return;
    };
    let _ = s.doc.run(client::Command::Set {
        node,
        key: client::layout::CLASS.to_string(),
        value: format!("{class} hover:bg-ink"),
    });
    s.doc.editor.selection_mut().select(node);
    s.preview = doc::resolve::Preview::Hover;
}

/// D-37 — the JSX panel on a selected subtree.
pub(crate) fn scene_jsx(s: &mut State) {
    crate::scenes::scene_live(s);
    let Some(page) = s.active_page() else {
        return;
    };
    let Some(frame) = s.doc.editor.children(page).first().copied() else {
        return;
    };
    s.doc.editor.selection_mut().select(frame);
    s.inspector_code = true;
}

/// D-54 — the palette up over the live editor.
pub(crate) fn scene_palette(s: &mut State) {
    crate::scenes::scene_live(s);
    s.open_palette();
}

/// D-55 — quick insert over the live editor.
pub(crate) fn scene_insert(s: &mut State) {
    crate::scenes::scene_live(s);
    s.open_insert();
}

/// D-56 — the export dialog over the live editor.
pub(crate) fn scene_export(s: &mut State) {
    crate::scenes::scene_live(s);
    s.open_export();
}

/// D-59 — the toast stack over the live editor, one of each tone.
pub(crate) fn scene_toasts(s: &mut State) {
    crate::scenes::scene_live(s);
    s.clock = 0.0;
    s.toast(
        crate::toast::Tone::Accept,
        "Exported 3 frames",
        "Saved to Downloads",
    );
    s.toast(
        crate::toast::Tone::Accent,
        "Copied as JSX",
        "12 lines on the clipboard",
    );
    s.toast(
        crate::toast::Tone::Reject,
        "Couldn't sync changes",
        "Another editor saved first. Reload, then try again.",
    );
}

/// D-49 / D-50: the sidebar, the pins and one open thread, from rows the
/// scene seeds directly: the fetch is a spawn the headless runner cannot
/// answer, and what these capture is the fold and the drawing, not HTTP.
pub(crate) fn scene_comments(s: &mut State) {
    crate::scenes::scene_live(s);
    s.workspace.me = crate::api::Me {
        name: Some("Puru Dahal".to_owned()),
        workspace: Some("Puru's workspace".to_owned()),
        plan: Some("Free".to_owned()),
        email: Some("puru@dahal.me".to_owned()),
        workspace_id: Some("org_1".to_owned()),
    };
    s.file = Some(crate::api::FileRow {
        id: "file_scene".to_owned(),
        name: "Checkout flow".to_owned(),
        project: None,
        updated_at: 0,
    });
    // A pin needs a node that is really on the page.
    let node = s
        .active_page()
        .map(|page| s.doc.editor.children(page))
        .and_then(|frames| frames.first().copied())
        .map(|frame| frame.to_string());
    s.now = 1_000_000;
    let row = |id: &str, parent: Option<&str>, author: &str, body: &str, agent: bool, at: u64| {
        crate::api::CommentRow {
            id: id.to_owned(),
            parent_id: parent.map(ToOwned::to_owned),
            author_id: author.to_lowercase(),
            author: author.to_owned(),
            node_id: if parent.is_none() { node.clone() } else { None },
            body: body.to_owned(),
            via_agent: agent,
            resolved: false,
            created_at: at,
        }
    };
    s.comments = vec![
        row(
            "cmnt_1",
            None,
            "Mira Soto",
            "The pay button should be full width on mobile. It is getting lost next to the total.",
            false,
            s.now - 7_200,
        ),
        row(
            "cmnt_2",
            Some("cmnt_1"),
            "Puru Dahal",
            "Good catch, let's make it w-full below sm.",
            false,
            s.now - 3_600,
        ),
        row(
            "cmnt_3",
            Some("cmnt_1"),
            "Agent",
            "Set Pay button to w-full at the sm breakpoint. One class changed, saved.",
            true,
            s.now - 720,
        ),
    ];
    s.comments_open = true;
    s.open_thread = Some("cmnt_1".to_owned());
}

/// D-51: the share modal while the file is invite-only: the member list
/// and the access dropdown, no link minted yet.
pub(crate) fn scene_share_invite(s: &mut State) {
    crate::scenes::scene_live(s);
    s.workspace.me = crate::api::Me {
        name: Some("Puru Dahal".to_owned()),
        workspace: Some("Puru's workspace".to_owned()),
        plan: Some("Free".to_owned()),
        email: Some("puru@dahal.me".to_owned()),
        workspace_id: Some("org_1".to_owned()),
    };
    s.file = Some(crate::api::FileRow {
        id: "file_scene".to_owned(),
        name: "Checkout flow".to_owned(),
        project: None,
        updated_at: 0,
    });
    s.share_open = true;
}

/// D-52: the share modal with a minted link up.
pub(crate) fn scene_share(s: &mut State) {
    crate::scenes::scene_live(s);
    s.file = Some(crate::api::FileRow {
        id: "file_scene".to_owned(),
        name: "Checkout flow".to_owned(),
        project: None,
        updated_at: 0,
    });
    s.share_open = true;
    s.share_link = Some(crate::api::ShareLink {
        id: "share_scene".to_owned(),
        url: "https://view.freshdesign.ai/9MKQ2XV7NPR4ST8WY1ZB3CJNHD".to_owned(),
        allow_copy: false,
        show_comments: true,
    });
}

/// Scene setup: an absolute node selected, with the constraints block up.
///
/// Phase A's Position story in one picture: X and Y editable, the pad and
/// the two anchor menus visible, the Auto layout checkboxes reflecting it.
pub(crate) fn scene_absolute(s: &mut State) {
    crate::scenes::scene_live(s);
    let Some(page) = s.active_page() else { return };
    let frame = s.doc.editor.children(page)[0];
    let Some(child) = s.doc.editor.children(frame).last().copied() else {
        return;
    };
    s.doc.editor.selection_mut().select(child);
    s.toggle_absolute();
}

/// Scene setup: the padding diamond open with four different sides.
pub(crate) fn scene_padding(s: &mut State) {
    crate::scenes::scene_live(s);
    let Some(page) = s.active_page() else { return };
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    use doc::layout::Side;
    s.apply_change(client::layout::Change::PaddingSide(Side::Top, 16.0));
    s.apply_change(client::layout::Change::PaddingSide(Side::Left, 24.0));
    s.apply_change(client::layout::Change::PaddingSide(Side::Right, 24.0));
    s.apply_change(client::layout::Change::PaddingSide(Side::Bottom, 16.0));
}

/// Scene setup: the corner popover open over disagreeing corners.
pub(crate) fn scene_corners(s: &mut State) {
    crate::scenes::scene_live(s);
    let Some(page) = s.active_page() else { return };
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    s.set_field_to(crate::inspector::Field::CornerTL, 8.0);
    s.set_field_to(crate::inspector::Field::CornerBR, 12.0);
}

/// Scene setup: a multiplied node, with bounds on its width.
///
/// One picture for the two remaining Phase A states: the blend word in the
/// Appearance row and the min/max fields under W/H.
pub(crate) fn scene_blend(s: &mut State) {
    crate::scenes::scene_live(s);
    let Some(page) = s.active_page() else { return };
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    s.choose_blend("multiply");
    use doc::layout::Dim;
    s.apply_change(client::layout::Change::Limit {
        dim: Dim::Width,
        max: false,
        px: Some(320.0),
    });
    s.apply_change(client::layout::Change::Limit {
        dim: Dim::Width,
        max: true,
        px: Some(1280.0),
    });
}

/// Scene setup: D-32's Selection colours over a multi-select, with the
/// replace row open on the most-used colour.
pub(crate) fn scene_colours(s: &mut State) {
    crate::scenes::scene_live(s);
    let Some(page) = s.active_page() else { return };
    let frame = s.doc.editor.children(page)[0];
    let children = s.doc.editor.children(frame);
    let picked: Vec<crdt::NodeId> = children.iter().copied().take(3).collect();
    s.doc.editor.selection_mut().set(picked);
    s.colour_row = Some(0);
}

/// Scene setup: the picker's Custom tab over the selection's fill (D-31).
pub(crate) fn scene_picker(s: &mut State) {
    crate::scenes::scene_live(s);
    let Some(page) = s.active_page() else { return };
    let frame = s.doc.editor.children(page)[0];
    s.doc.editor.selection_mut().select(frame);
    s.open_picker(crate::picker::Target::Fill);
    s.picker_hsva = [0.58, 1.0, 0.93, 0.8];
}

/// Scene setup: D-31's paint stack on one node: a gradient over the fill
/// with a layer blend, a drop shadow with its editor open.
pub(crate) fn scene_paint(s: &mut State) {
    crate::scenes::scene_live(s);
    let Some(page) = s.active_page() else { return };
    let frame = s.doc.editor.children(page)[0];
    // A plain rect, inserted the way a tool would, carrying every paint
    // family at once in explicit, loud values: this capture is the proof the
    // renderer draws what the rows say, so the gradient, the shadow and the
    // dashes must be unmissable in it. A non-flex leaf keeps the sections
    // above Fill short, so Fill, Stroke and Effects sit on screen in the
    // capture rather than below the resting scroll of the rail.
    // Two of them, because the flatten gives a selected node's border slot
    // to the selection ring: the first stays unselected so the dashes are
    // really on screen, the second is selected so the panel shows every row.
    let swatch = |name: &str, class: &str| client::Command::Insert {
        parent: frame,
        place: client::Place::Last,
        props: vec![
            (client::tree::NAME.to_string(), name.to_string()),
            (client::tree::TAG.to_string(), "div".to_string()),
            (client::layout::CLASS.to_string(), class.to_string()),
        ],
    };
    let loud = concat!(
        "w-40 h-20 bg-linear-to-r from-[#2563EB] to-[#17C964] ",
        "shadow-[0px_16px_32px_0px_rgb(0_0_0_/_0.5)] ",
        "border-3 border-dashed border-[#18181B]",
    );
    if let Ok(applied) = s.doc.run(swatch("Dashes", loud)) {
        s.agent.record(&applied.ops);
        s.edits += 1;
    }
    let blurred = format!("{loud} blur-[2px] backdrop-blur-[12px]");
    if let Ok(applied) = s.doc.run(swatch("Blur", &blurred)) {
        s.agent.record(&applied.ops);
        s.edits += 1;
        if let Some(node) = applied.ops.iter().find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        }) {
            s.doc.editor.selection_mut().select(node);
        }
    }
    s.effect_open = Some(crate::effects::Effect::LayerBlur);
    s.gradient_open = true;
}

/// Scene setup: D-18, editing in place: the Heading mid-edit with a
/// selection, the toolbar above, the chip below.
pub(crate) fn scene_typing(s: &mut State) {
    crate::scenes::scene_live(s);
    let Some(page) = s.active_page() else { return };
    let frame = s.doc.editor.children(page)[0];
    let Some(panel) = s.doc.editor.children(frame).get(1).copied() else {
        return;
    };
    let Some(heading) = s.doc.editor.children(panel).first().copied() else {
        return;
    };
    // A snap renders without the frame loop, so the canvas geometry the
    // overlay is pinned by is baked here: the standard shell's slot, the
    // same numbers the presence tests use.
    s.doc.measured([240.0, 36.0, 936.0, 864.0]);
    // The seed draws its text layers as ink bars (placeholder artwork), so
    // the edited node first becomes a real reading surface: no bar, dark
    // ink on the panel, like any text a person would actually edit.
    s.doc.editor.selection_mut().select(heading);
    s.remove_fill();
    s.set_type("text-ink");
    s.begin_text_edit(heading);
    s.text_field.text = "Order summary".to_owned();
    s.sync_text_edit();
    s.text_field.set_selection(0, 5);
}

/// Scene setup: Phase E's structure surfaces in one pose. A frame in grid
/// mode with three columns (the Grid section shows), a vertical guide on
/// the page and a 12-column layout grid on the frame (the chrome draws
/// both over the rulers and frame labels that are always on).
pub(crate) fn scene_grid(s: &mut State) {
    scene_live(s);
    let Some(page) = s.active_page() else { return };
    let Some(frame) = s.doc.editor.children(page).first().copied() else {
        return;
    };
    s.doc.editor.selection_mut().select(frame);
    s.apply_change(client::layout::Change::GridMode);
    s.apply_change(client::layout::Change::GridCols(3));
    let _ = s.doc.run(client::Command::Set {
        node: page,
        key: crate::guides::GUIDES_KEY.to_string(),
        value: "v180".to_string(),
    });
    let _ = s.doc.run(client::Command::Set {
        node: frame,
        key: "prop:layout-grid".to_string(),
        value: "cols:12 gutter:20 margin:0 color:#FF00001A".to_string(),
    });
    s.grids_shown = true;
}

/// Scene setup: a multi-select whose widths disagree, so the W field
/// wears the Mixed state the batch seam renders (0046).
pub(crate) fn scene_batch(s: &mut State) {
    scene_live(s);
    let Some(page) = s.active_page() else { return };
    let Some(frame) = s.doc.editor.children(page).first().copied() else {
        return;
    };
    let children = s.doc.editor.children(frame);
    if children.len() < 2 {
        return;
    }
    s.doc.editor.selection_mut().set([children[0], children[1]]);
}
