//! Scripted integration tests for Wave 2 Vector Mode and Motion Mode:
//! Bezier path creation, Pen plotting, anchor editing, constructive Booleans,
//! stroke outlining, GPU mesh emission, keyframe scrubbing, animation export,
//! pose transforms, and dual-theme showcase rendering.

use crate::State;
use crate::canvas_host::HasView;
use crate::creative_state::EditorMode;
use crate::live::live_view;
use crate::vector_motion_state::VectorTool;

fn live_state() -> State {
    let mut s = State {
        signin: false,
        auth_auto: false,
        splash_on: false,
        live: true,
        ..State::default()
    };
    if let Some(page) = s.active_page()
        && let Some(frame) = s.doc.editor.children(page).first().copied()
    {
        let target = s
            .doc
            .editor
            .children(frame)
            .get(1)
            .copied()
            .unwrap_or(frame);
        s.doc.editor.selection_mut().select(target);
    }
    s
}

#[test]
fn vector_workflow_pen_booleans_outline_and_gpu_meshes() {
    let mut s = live_state();
    s.set_editor_mode(EditorMode::Vector);

    // 1. Insert a built-in shape and verify GPU mesh emission.
    let star = s.insert_vector_shape("star").expect("insert star");
    let star_path = client::vector_motion::read_path(&s.doc.editor, star).expect("star path");
    assert!(!star_path.is_empty());

    // Nudge active anchor and toggle smooth/corner mode.
    let before_pos = star_path.subpaths[0].anchors[0].pos;
    s.nudge_active_anchor(6.0, -4.0);
    let nudged = client::vector_motion::read_path(&s.doc.editor, star).expect("nudged path");
    assert!((nudged.subpaths[0].anchors[0].pos[0] - (before_pos[0] + 6.0)).abs() < 1e-3);
    assert!((nudged.subpaths[0].anchors[0].pos[1] - (before_pos[1] - 4.0)).abs() < 1e-3);

    s.toggle_active_anchor_smooth();
    let smoothed = client::vector_motion::read_path(&s.doc.editor, star).expect("smooth path");
    assert_eq!(
        smoothed.subpaths[0].anchors[0].mode,
        vector::HandleMode::Mirrored
    );

    // Cycle active anchor forward and back.
    s.cycle_active_anchor(1);
    assert_eq!(s.vm.active_anchor, Some((0, 1)));
    s.cycle_active_anchor(-1);
    assert_eq!(s.vm.active_anchor, Some((0, 0)));

    // 2. Pen plotting + closing builds a closed triangle path.
    s.set_vector_tool(VectorTool::Pen);
    s.pen_plot_point(120.0, 120.0);
    s.pen_plot_point(220.0, 120.0);
    s.pen_plot_point(170.0, 210.0);
    let pen_node = s.vm.pen_node.expect("active pen node");
    let open_path = client::vector_motion::read_path(&s.doc.editor, pen_node).expect("pen path");
    assert_eq!(open_path.subpaths[0].anchors.len(), 3);
    assert!(!open_path.subpaths[0].closed);

    s.pen_close_path();
    let closed_path =
        client::vector_motion::read_path(&s.doc.editor, pen_node).expect("closed pen path");
    assert!(closed_path.subpaths[0].closed);
    assert_eq!(s.vm.vector_tool, VectorTool::NodeEdit);

    // 3. Boolean Subtract between two overlapping shapes shrinks area and removes operand B.
    let rect_a = s.insert_vector_shape("rect").expect("rect a");
    let rect_b = s.insert_vector_shape("rect").expect("rect b");
    let mut shifted = vector::VectorPath::rect(80.0, 80.0, 0.0);
    shifted.translate(40.0, 20.0);
    let cmd_b = client::vector_motion::set_path(&s.doc.editor, rect_b, &shifted).expect("set b");
    s.doc.run(cmd_b).expect("apply b");
    s.doc.editor.selection_mut().set(vec![rect_a, rect_b]);

    let area_before = vector::tessellate_fill(
        &client::vector_motion::read_path(&s.doc.editor, rect_a).expect("a"),
        vector::DEFAULT_TOLERANCE,
    )
    .area();
    s.apply_vector_boolean(vector::BoolOp::Subtract);
    let after_bool = client::vector_motion::read_path(&s.doc.editor, rect_a).expect("subtracted");
    let area_after = vector::tessellate_fill(&after_bool, vector::DEFAULT_TOLERANCE).area();
    assert!(
        area_after < area_before - 1000.0,
        "expected subtract area {area_after} < {area_before}"
    );
    assert!(!s.doc.editor.is_live(rect_b));

    // 4. Stroke style controls and Outline Stroke convert an open wave into a closed fillable outline.
    let wave = s.insert_vector_shape("wave").expect("wave");
    s.nudge_vector_stroke_width(2.0);
    s.cycle_vector_cap();
    s.cycle_vector_join();
    s.cycle_vector_arrow();
    s.toggle_vector_dash();
    let style = client::vector_motion::read_stroke_style(&s.doc.editor, wave);
    assert!(style.width >= 5.5);
    assert!(!style.dash.is_empty());
    s.toggle_vector_dash();
    s.outline_selected_stroke();
    let outlined = client::vector_motion::read_path(&s.doc.editor, wave).expect("outlined wave");
    assert!(outlined.subpaths.iter().all(|sp| sp.closed));

    // 5. Scene emits non-empty GPU vector meshes including Bezier handles overlay.
    let gpu_scene = s.build_scene(true);
    assert!(
        !gpu_scene.meshes().is_empty(),
        "document_scene must emit non-empty MeshDraw entries for vector nodes"
    );
}

#[test]
fn motion_workflow_scrubbing_keyframes_export_and_scene_transform() {
    let mut s = live_state();
    s.set_editor_mode(EditorMode::Motion);
    let node = s.doc.editor.selection().key().expect("selected node");

    // Capture baseline geometry before applying motion.
    let base_scene = s.build_scene(true);
    let page = s.active_page().expect("page");
    let base_rect = crate::document_scene::rects(&s.doc.editor, page, s.active())
        .into_iter()
        .find(|r| r.node == node)
        .expect("node rect");

    // Apply built-in preset and scrub through 0ms, 360ms, and 700ms.
    s.apply_motion_preset("spring_pop");
    let clip = client::vector_motion::read_motion(&s.doc.editor, node).expect("clip");
    assert_eq!(clip.name, "Spring Pop");

    s.scrub_motion_ms(0.0);
    let pose0 = client::vector_motion::evaluate_motion(&s.doc.editor, node, 0.0).expect("pose 0");
    assert!((pose0.scale - 0.82).abs() < 1e-3);

    s.scrub_motion_ms(360.0);
    assert!((s.vm.motion_time_ms - 360.0).abs() < 1e-3);
    let pose360 =
        client::vector_motion::evaluate_motion(&s.doc.editor, node, 360.0).expect("pose 360");
    assert!(pose360.scale > 0.82);

    // Add a custom X offset keyframe at 360ms and verify document_scene transforms the node.
    s.set_motion_track(motion::TrackProp::X);
    s.set_motion_easing(motion::Easing::EaseOut);
    s.add_motion_keyframe_at_playhead(Some(42.0));
    let with_kf = client::vector_motion::read_motion(&s.doc.editor, node).expect("clip with kf");
    assert!(
        with_kf
            .tracks
            .iter()
            .any(|t| t.prop == motion::TrackProp::X && t.keyframes.len() == 1)
    );

    let animated_scene = s.build_scene(true);
    let expected_cx = base_rect.x + crate::document_scene::INSET + base_rect.w * 0.5 + 42.0;
    let moved = animated_scene.nodes().iter().any(|n| {
        let cx = n.rect[0] + n.rect[2] * 0.5;
        (cx - expected_cx).abs() < 2.0
    });
    assert!(
        moved,
        "document_scene must transform animated node center at playhead (expected cx={expected_cx}, base nodes={})",
        base_scene.nodes().len()
    );

    // Export CSS, Framer Motion, and SwiftUI snippets cleanly.
    for (target, needle) in [
        (motion::MotionExportTarget::CssKeyframes, "@keyframes"),
        (motion::MotionExportTarget::FramerMotion, "<motion.div"),
        (motion::MotionExportTarget::SwiftUI, ".animation("),
    ] {
        s.set_motion_export_target(target);
        let code = s.copy_motion_code().expect("exported animation code");
        assert!(
            code.contains(needle),
            "target {target:?} output missing '{needle}'"
        );
    }

    // Remove the X keyframe at playhead and verify scrub to 700ms reaches settled scale 1.0.
    s.remove_motion_keyframe_at_playhead();
    let after_rem = client::vector_motion::read_motion(&s.doc.editor, node).expect("clip");
    assert!(
        !after_rem
            .tracks
            .iter()
            .any(|t| t.prop == motion::TrackProp::X)
    );
    s.scrub_motion_ms(700.0);
    let pose700 =
        client::vector_motion::evaluate_motion(&s.doc.editor, node, 700.0).expect("pose 700");
    assert!((pose700.scale - 1.0).abs() < 1e-3);

    // Clock advance moves playhead forward while playing.
    s.toggle_motion_loop();
    s.scrub_motion_ms(100.0);
    s.toggle_motion_playing();
    assert!(s.advance_motion_clock(1.0));
    assert!(s.advance_motion_clock(1.05));
    assert!((s.vm.motion_time_ms - 150.0).abs() < 1e-2);
}

#[test]
fn vector_and_motion_live_scenes_render_in_both_themes() {
    for (name, scene_fn, expect_meshes) in [
        (
            "live-mode-vector",
            crate::creative_scenes::scene_mode_vector as fn(&mut State),
            true,
        ),
        (
            "live-mode-motion",
            crate::creative_scenes::scene_mode_motion as fn(&mut State),
            false,
        ),
    ] {
        for dark in [true, false] {
            let mut s = State {
                splash_on: false,
                signin: false,
                auth_auto: false,
                ..State::default()
            };
            scene_fn(&mut s);
            s.theme = if dark {
                crate::theme::Theme::Dark
            } else {
                crate::theme::Theme::Light
            };
            let _el = live_view(&s, ui::tokens::Palette::new(dark), dark);
            let gpu_scene = s.build_scene(dark);
            if expect_meshes {
                let has_solid_ring = gpu_scene
                    .meshes()
                    .iter()
                    .any(|m| m.shader.is_none() && m.vertices.len() > 20 && m.fill[2] > 0.8);
                let has_shader_heart = gpu_scene
                    .meshes()
                    .iter()
                    .any(|m| m.shader.is_some() && m.vertices.len() > 20);
                assert!(
                    has_solid_ring && has_shader_heart,
                    "{name} (dark={dark}) must emit BOTH solid Boolean Ring and Aurora Heart meshes"
                );
            }
        }
    }
}
