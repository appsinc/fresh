//! Scripted integration tests for Wave 1 unified multi-mode creative editor:
//! Design, Vector, Photo, Shaders, Motion, and Code modes.

use crate::State;
use crate::canvas_host::HasView;
use crate::creative_state::EditorMode;
use crate::live::live_view;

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
fn all_six_editor_modes_render_in_both_themes() {
    for &mode in EditorMode::all() {
        for theme in [crate::theme::Theme::Dark, crate::theme::Theme::Light] {
            let mut s = live_state();
            s.theme = theme;
            s.set_editor_mode(mode);
            assert_eq!(s.creative.mode, mode);
            let dark = theme == crate::theme::Theme::Dark;
            let _tree = live_view(&s, ui::tokens::Palette::new(dark), dark);
        }
    }
}

#[test]
fn shaders_workflow_and_canvas_node_emission() {
    let mut s = live_state();
    let node = s.doc.editor.selection().key().expect("selected node");

    // Apply built-in preset and verify canvas scene emits ShaderFill.
    s.apply_shader_preset("aurora");
    let spec = client::creative::read_shader(&s.doc.editor, node).expect("aurora spec");
    assert_eq!(spec.preset, "aurora");
    assert!(s.has_animated_shaders());

    let scene = s.build_scene(true);
    let gpu_node = scene
        .nodes()
        .iter()
        .find(|n| n.shader.is_some())
        .expect("canvas scene must emit Node.shader");
    let fill = gpu_node.shader.expect("shader fill");
    assert_eq!(fill.preset_id, spec.preset_gpu_id());
    assert_eq!(fill.params, spec.pack_uniforms());

    // Nudge float parameter and verify clamped update.
    let before_speed = spec.get_param("speed").expect("speed").value[0];
    s.nudge_shader_param("speed", 0.25);
    let after_spec = client::creative::read_shader(&s.doc.editor, node).expect("updated spec");
    let after_speed = after_spec.get_param("speed").expect("speed").value[0];
    assert!(
        (after_speed - (before_speed + 0.25)).abs() < 1e-4,
        "expected speed to nudge by +0.25"
    );

    // Cycle color parameter and confirm the swatch changes visibly.
    let before_color = after_spec.get_param("color1").expect("color1").value;
    s.cycle_shader_color("color1");
    let color_spec = client::creative::read_shader(&s.doc.editor, node).expect("color spec");
    let after_color = color_spec.get_param("color1").expect("color1").value;
    assert_ne!(before_color, after_color);

    // Invalid custom WGSL sets shader_error without crashing.
    s.creative.shader_wgsl = rune::TextEdit::new("fn shade(uv: vec2<f32>) { while (true) {} }");
    s.apply_custom_shader_wgsl();
    assert!(
        s.creative.shader_error.is_some(),
        "invalid WGSL must record shader_error"
    );

    // Valid custom WGSL with Bool param parses, clears error, and supports toggle_shader_bool.
    s.creative.shader_wgsl = rune::TextEdit::new(
        "// @param invert bool false Invert\n\
         fn shade(uv: vec2<f32>, time: f32, p: array<vec4<f32>, 16>) -> vec4<f32> {\n\
             return vec4<f32>(uv.x, uv.y, 0.5, 1.0);\n\
         }",
    );
    s.apply_custom_shader_wgsl();
    assert_eq!(s.creative.shader_error, None);
    let custom = client::creative::read_shader(&s.doc.editor, node).expect("custom shader");
    assert_eq!(custom.preset, "custom");
    assert_eq!(custom.get_param("invert").expect("invert").value[0], 0.0);

    s.toggle_shader_bool("invert");
    let toggled = client::creative::read_shader(&s.doc.editor, node).expect("toggled custom");
    assert_eq!(toggled.get_param("invert").expect("invert").value[0], 1.0);

    // Play/pause toggles shader_time().
    s.clock = 4.25;
    assert!((s.shader_time() - 4.25).abs() < 1e-4);
    s.toggle_shader_playing();
    assert_eq!(s.shader_time(), 0.0);

    // Clear removes shader completely.
    s.clear_node_shader();
    assert_eq!(client::creative::read_shader(&s.doc.editor, node), None);
    assert!(!s.has_animated_shaders());
}

#[test]
fn photo_workflow_and_canvas_node_emission() {
    let mut s = live_state();
    s.set_editor_mode(EditorMode::Photo);

    let (w, h, pixels) = crate::creative_scenes::synthetic_sunset_photo();
    s.assets
        .insert_decoded("demo-photo.png".to_owned(), w, h, pixels);

    let page = s.active_page().expect("page");
    let frame = s.doc.editor.children(page)[0];
    let applied = s
        .doc
        .run(client::Command::Insert {
            parent: frame,
            place: client::Place::First,
            props: vec![
                (client::tree::NAME.to_owned(), "Hero Photo".to_owned()),
                (client::tree::TAG.to_owned(), "div".to_owned()),
                (
                    client::layout::CLASS.to_owned(),
                    "w-full h-[200px] bg-[url(assets/demo-photo.png)] bg-cover".to_owned(),
                ),
            ],
        })
        .expect("insert photo node");
    let node = applied
        .ops
        .iter()
        .find_map(|op| match op {
            crdt::Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("photo node id");
    s.doc.editor.selection_mut().select(node);

    // Apply film preset and confirm canvas scene emits photo_grade uniforms.
    s.apply_photo_preset("portra_400");
    let grade = client::creative::read_photo_grade(&s.doc.editor, node);
    assert_eq!(grade.preset.as_deref(), Some("portra_400"));
    assert!(!grade.is_identity());

    let scene = s.build_scene(true);
    let graded_node = scene
        .nodes()
        .iter()
        .find(|n| n.photo_grade.is_some())
        .expect("canvas scene must emit Node.photo_grade for graded image");
    assert_eq!(graded_node.photo_grade, Some(grade.pack_uniforms()));

    // Nudge exposure, contrast, and straighten.
    let base_exp = grade.exposure;
    s.nudge_photo_field("exposure", 0.5);
    s.nudge_photo_field("contrast", 10.0);
    s.nudge_photo_field("straighten", 3.0);
    let nudged = client::creative::read_photo_grade(&s.doc.editor, node);
    assert!((nudged.exposure - (base_exp + 0.5)).abs() < 1e-4);
    assert!((nudged.contrast - (grade.contrast + 10.0)).abs() < 1e-4);
    assert!((nudged.crop.expect("crop").angle_deg - 3.0).abs() < 1e-4);

    // Backslash shortcut toggles before/after comparator in Photo mode.
    assert_eq!(nudged.before_after, None);
    let key_ev = rune::KeyEvent {
        key: rune::Key::Text("\\".into()),
        mods: rune::Mods::default(),
    };
    assert_eq!(crate::input::chords(&mut s, &key_ev), Some(true));
    assert_eq!(
        client::creative::read_photo_grade(&s.doc.editor, node).before_after,
        Some(0.5)
    );
    assert_eq!(crate::input::chords(&mut s, &key_ev), Some(true));
    assert_eq!(
        client::creative::read_photo_grade(&s.doc.editor, node).before_after,
        None
    );

    // Set crop aspect ratio.
    s.set_photo_crop_aspect(photo::AspectPreset::Square1x1);
    let cropped = client::creative::read_photo_grade(&s.doc.editor, node);
    assert_eq!(
        cropped.crop.expect("crop").aspect,
        photo::AspectPreset::Square1x1
    );

    // Reset returns to neutral identity grade.
    s.reset_node_photo_grade();
    assert!(client::creative::read_photo_grade(&s.doc.editor, node).is_identity());
}

#[test]
fn code_workflow_and_html_import() {
    let mut s = live_state();
    s.set_editor_mode(EditorMode::Code);

    // Attach a shader so WGSL target also has rich content.
    s.apply_shader_preset("mesh_gradient");

    for &target in codegen::CodeTarget::all() {
        s.set_code_target(target);
        let out = s.generated_code().expect("generated code");
        assert_eq!(out.target, target);
        assert!(
            !out.code.trim().is_empty(),
            "target {target:?} produced empty code"
        );
        match target {
            codegen::CodeTarget::ReactTailwind => assert!(out.code.contains("className")),
            codegen::CodeTarget::HtmlCss => assert!(out.code.contains("<style>")),
            codegen::CodeTarget::HtmlTailwind => assert!(out.code.contains("class=")),
            codegen::CodeTarget::SwiftUI => assert!(out.code.contains("struct")),
            codegen::CodeTarget::TokensDtcg => assert!(out.code.contains('{')),
            codegen::CodeTarget::Wgsl => assert!(out.code.contains("fn")),
        }
    }

    // Copy action records timestamp and copied marker.
    s.clock = 12.0;
    let copied = s.copy_generated_code().expect("copied output");
    assert!(!copied.is_empty());
    assert_eq!(s.creative.copied_code_at, Some(12.0));
    assert_eq!(s.copied.as_ref().map(|(k, _)| k.as_str()), Some("code"));

    // Import HTML / CSS snippet inserts real CRDT nodes and selects the first created node.
    let before_count = s.doc.editor.document().nodes().len();
    s.creative.html_import_open = true;
    s.creative.html_import_text = rune::TextEdit::new(
        r#"<div class="flex flex-col gap-3 p-4" data-name="Imported Card"><h2>Welcome</h2></div>"#,
    );
    s.import_html_from_panel();
    let after_count = s.doc.editor.document().nodes().len();
    assert!(
        after_count >= before_count + 2,
        "expected imported snippet to insert at least 2 nodes"
    );
    let selected = s
        .doc
        .editor
        .selection()
        .key()
        .expect("selected imported node");
    assert_eq!(
        s.doc.editor.document().get(selected, client::tree::NAME),
        Some("Imported Card")
    );
    assert!(
        s.creative
            .html_import_status
            .as_deref()
            .is_some_and(|m| m.contains("Inserted"))
    );
}

#[test]
fn creative_live_scenes_render_in_both_themes() {
    for scene_fn in [
        crate::creative_scenes::scene_mode_shaders,
        crate::creative_scenes::scene_mode_photo,
        crate::creative_scenes::scene_mode_code,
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
            let _gpu_scene = s.build_scene(dark);
        }
    }
}
