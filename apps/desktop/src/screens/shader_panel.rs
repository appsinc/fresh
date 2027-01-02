//! Shaders Mode right inspector panel: 12 live GPU presets, dynamic uniform
//! parameters, playback toggle, and custom WGSL authoring.

use rune::{El, col, el, row, text};
use shaders::{ParamKind, ShaderParam, ShaderSpec};
use ui::c;
use ui::chrome::{inspector, prop_header};
use ui::control::{
    Emphasis, body_style, button, field_shell, input, label_style, micro_mono_style, micro_style,
    mono_label_style, status_style, ui_style,
};
use ui::tokens::{Palette, radius, space};

/// Render the Shaders Mode inspector panel for the active selection.
#[must_use]
pub(crate) fn view(s: &crate::State, p: Palette) -> El {
    let selected = s.doc.editor.selection().key();
    let active_spec = selected.and_then(|node| client::creative::read_shader(&s.doc.editor, node));
    let active_preset = active_spec.as_ref().map(|spec| spec.preset.as_str());
    let layer_name = selected.map(|node| {
        s.doc
            .editor
            .document()
            .get(node, client::tree::NAME)
            .unwrap_or("Layer")
            .to_owned()
    });

    let mut sections = vec![
        header(s.creative.shader_playing, active_spec.is_some(), p),
        el().key("sh-rule-top").w_full().h(1.0).fill(c(p.line)),
        layer_caption(layer_name.as_deref(), active_preset, p),
        prop_header("sh-presets-h", "Presets", None, p),
        preset_grid(active_preset, p),
        el().key("sh-rule-params").w_full().h(1.0).fill(c(p.line)),
        prop_header("sh-params-h", "Parameters", None, p),
        parameters_section(active_spec.as_ref(), p),
        el().key("sh-rule-wgsl").w_full().h(1.0).fill(c(p.line)),
        custom_wgsl_section(s, p),
    ];

    // Keep spacing at the bottom so scrolled controls clear the panel foot.
    sections.push(el().key("sh-foot-pad").w_full().h(space::S6));
    inspector(p, sections)
}

fn header(playing: bool, has_shader: bool, p: Palette) -> El {
    let play_label = if playing { "Pause" } else { "Play" };
    row()
        .key("sh-top")
        .w_full()
        .h(40.0)
        .center_y()
        .px(space::S5)
        .gap(space::S2)
        .child(text("Shaders").font(ui_style()).color(c(p.text)).grow(1.0))
        .child(
            small_btn("shader-play", play_label, playing, p)
                .on_press(|st: &mut crate::State| st.toggle_shader_playing()),
        )
        .child(small_btn("shader-clear", "Clear", false, p).on_press(
            move |st: &mut crate::State| {
                if has_shader {
                    st.clear_node_shader();
                }
            },
        ))
}

fn layer_caption(layer_name: Option<&str>, active_preset: Option<&str>, p: Palette) -> El {
    let label = match (layer_name, active_preset) {
        (Some(name), Some(preset)) => format!("{name} / {preset}"),
        (Some(name), None) => format!("{name} / No shader"),
        (None, _) => "Select a layer to attach a GPU shader".to_owned(),
    };
    row()
        .key("sh-layer")
        .w_full()
        .px(space::S5)
        .pt(space::S3)
        .pb(space::S2)
        .child(
            text(label)
                .font(status_style())
                .color(c(p.text_dim))
                .clip_soft(0.0),
        )
}

fn preset_grid(active_preset: Option<&str>, p: Palette) -> El {
    let presets = shaders::all_presets();
    let mut grid = col()
        .key("sh-preset-grid")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S2);

    for (row_idx, pair) in presets.chunks(2).enumerate() {
        let mut r = row()
            .key(format!("sh-prow-{row_idx}"))
            .w_full()
            .gap(space::S2);
        for preset in pair {
            let active = active_preset == Some(preset.id);
            let preset_id = preset.id;
            let mut dots = row()
                .key(format!("sh-dots-{}", preset.id))
                .center_y()
                .gap(3.0);
            for (c_idx, rgba) in preset.preview_colors.iter().enumerate() {
                dots = dots.child(
                    el().key(format!("sh-dot-{}-{c_idx}", preset.id))
                        .size(9.0, 9.0)
                        .radius(4.5)
                        .fill(srgb_color(*rgba))
                        .border(1.0, c(p.line)),
                );
            }
            let card = col()
                .key(format!("sh-preset-{}", preset.id))
                .role("button")
                .label(preset.name)
                .focusable(true)
                .grow(1.0)
                .min_w(0.0)
                .padding(space::S3)
                .gap(3.0)
                .radius(radius::CARD)
                .fill(c(if active { p.raised } else { p.well }))
                .border(1.0, c(if active { p.accent } else { p.line }))
                .child(dots)
                .child(
                    text(preset.name)
                        .font(label_style())
                        .color(c(p.text))
                        .clip_soft(0.0),
                )
                .child(
                    text(preset.category)
                        .font(micro_style())
                        .color(c(p.text_faint))
                        .clip_soft(0.0),
                )
                .on_press(move |st: &mut crate::State| st.apply_shader_preset(preset_id));
            r = r.child(card);
        }
        grid = grid.child(r);
    }
    grid
}

fn parameters_section(spec: Option<&ShaderSpec>, p: Palette) -> El {
    let Some(spec) = spec else {
        return col()
            .key("sh-no-params")
            .w_full()
            .min_w(0.0)
            .px(space::S5)
            .pb(space::S4)
            .child(
                text("Pick a preset above to fill this layer with a live procedural GPU shader.")
                    .font(status_style())
                    .color(c(p.text_faint))
                    .w_full()
                    .wrap(),
            );
    };

    let mut list = col()
        .key("sh-params-list")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S3);
    for (idx, param) in spec.params.iter().enumerate() {
        list = list.child(param_row(idx, param, p));
    }
    list
}

fn param_row(idx: usize, param: &ShaderParam, p: Palette) -> El {
    let name = param.name.clone();
    match param.kind {
        ParamKind::Color => {
            let hex = rgba_hex(param.value);
            row()
                .key(format!("sh-p-{idx}"))
                .w_full()
                .h(24.0)
                .center_y()
                .gap(space::S3)
                .child(
                    text(param.label.clone())
                        .font(body_style())
                        .color(c(p.text_dim))
                        .grow(1.0)
                        .clip_soft(0.0),
                )
                .child(text(hex).font(micro_mono_style()).color(c(p.text_faint)))
                .child(
                    row()
                        .key(format!("sh-swatch-{idx}"))
                        .role("button")
                        .label(format!("Cycle {}", param.label))
                        .focusable(true)
                        .size(22.0, 18.0)
                        .radius(radius::CONTROL)
                        .fill(srgb_color(param.value))
                        .border(1.0, c(p.line_strong))
                        .on_press(move |st: &mut crate::State| st.cycle_shader_color(&name)),
                )
        }
        ParamKind::Float | ParamKind::Vec2 => {
            let val = param.value[0];
            let span = (param.max - param.min).max(f32::EPSILON);
            let frac = ((val - param.min) / span).clamp(0.0, 1.0);
            let step = param.step.max(0.01);
            let dec_name = name.clone();
            let inc_name = name;
            let formatted = if param.kind == ParamKind::Vec2 {
                format!("{:.2}, {:.2}", param.value[0], param.value[1])
            } else {
                format!("{val:.2}")
            };
            col()
                .key(format!("sh-p-{idx}"))
                .w_full()
                .gap(3.0)
                .child(
                    row()
                        .key(format!("sh-ph-{idx}"))
                        .w_full()
                        .center_y()
                        .child(
                            text(param.label.clone())
                                .font(status_style())
                                .color(c(p.text_dim))
                                .grow(1.0)
                                .clip_soft(0.0),
                        )
                        .child(text(formatted).font(mono_label_style()).color(c(p.text))),
                )
                .child(
                    row()
                        .key(format!("sh-pb-{idx}"))
                        .w_full()
                        .center_y()
                        .gap(space::S2)
                        .child(step_btn(format!("sh-dec-{idx}"), "-", p).on_press(
                            move |st: &mut crate::State| st.nudge_shader_param(&dec_name, -step),
                        ))
                        .child(fill_bar(format!("sh-bar-{idx}"), frac, p))
                        .child(step_btn(format!("sh-inc-{idx}"), "+", p).on_press(
                            move |st: &mut crate::State| st.nudge_shader_param(&inc_name, step),
                        )),
                )
        }
        ParamKind::Bool => {
            let on = param.value[0] >= 0.5;
            row()
                .key(format!("sh-p-{idx}"))
                .w_full()
                .h(24.0)
                .center_y()
                .gap(space::S3)
                .child(
                    text(param.label.clone())
                        .font(body_style())
                        .color(c(p.text_dim))
                        .grow(1.0)
                        .clip_soft(0.0),
                )
                .child(
                    small_btn(
                        &format!("sh-bool-{idx}"),
                        if on { "On" } else { "Off" },
                        on,
                        p,
                    )
                    .on_press(move |st: &mut crate::State| st.toggle_shader_bool(&name)),
                )
        }
        ParamKind::Enum => {
            let choice = param
                .choices
                .get(param.value[0].round() as usize)
                .map_or("Option", String::as_str);
            row()
                .key(format!("sh-p-{idx}"))
                .w_full()
                .h(24.0)
                .center_y()
                .gap(space::S3)
                .child(
                    text(param.label.clone())
                        .font(body_style())
                        .color(c(p.text_dim))
                        .grow(1.0)
                        .clip_soft(0.0),
                )
                .child(
                    small_btn(&format!("sh-enum-{idx}"), choice, false, p)
                        .on_press(move |st: &mut crate::State| st.cycle_shader_enum(&name)),
                )
        }
    }
}

fn custom_wgsl_section(s: &crate::State, p: Palette) -> El {
    let mut section = col()
        .key("sh-wgsl-sec")
        .w_full()
        .min_w(0.0)
        .px(space::S5)
        .py(space::S4)
        .gap(space::S3)
        .child(
            row().key("sh-wgsl-head").w_full().center_y().child(
                button(
                    "shader-custom-toggle",
                    if s.creative.shader_custom_open {
                        "Hide Custom WGSL"
                    } else {
                        "Custom WGSL"
                    },
                    Emphasis::Secondary,
                    p,
                )
                .on_press(|st: &mut crate::State| st.toggle_shader_custom()),
            ),
        );

    if s.creative.shader_custom_open {
        section = section.child(field_shell(
            "shader-wgsl-shell",
            p,
            input(
                &s.creative.shader_wgsl,
                "// @param speed float 1.0 0.0 4.0\nfn shade(uv: vec2<f32>) -> vec4<f32>",
                p,
            )
            .key("shader-wgsl-input")
            .label("Custom WGSL shader source")
            .on_edit(|st: &mut crate::State| &mut st.creative.shader_wgsl),
        ));
        if let Some(err) = &s.creative.shader_error {
            section = section.child(
                col()
                    .key("shader-wgsl-err-box")
                    .w_full()
                    .min_w(0.0)
                    .padding(space::S3)
                    .radius(radius::CONTROL)
                    .fill(c(p.well))
                    .border(1.0, c(p.reject))
                    .child(
                        text(err.clone())
                            .font(micro_mono_style())
                            .color(c(p.reject))
                            .w_full()
                            .wrap(),
                    ),
            );
        }
        section = section.child(
            row().key("shader-wgsl-actions").w_full().child(
                button("shader-wgsl-apply", "Apply WGSL", Emphasis::Primary, p)
                    .on_press(|st: &mut crate::State| st.apply_custom_shader_wgsl()),
            ),
        );
    }
    section
}

fn fill_bar(key: String, frac: f32, p: Palette) -> El {
    let filled = (frac.clamp(0.0, 1.0) * 140.0).round();
    row()
        .key(key)
        .grow(1.0)
        .h(6.0)
        .radius(3.0)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(
            el().key("fill")
                .w(filled)
                .h(4.0)
                .radius(2.0)
                .fill(c(p.accent)),
        )
}

fn step_btn(key: String, glyph: &'static str, p: Palette) -> El {
    row()
        .key(key)
        .role("button")
        .label(glyph)
        .focusable(true)
        .center()
        .size(20.0, 20.0)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(text(glyph).font(mono_label_style()).color(c(p.text_dim)))
}

fn small_btn(key: &str, label: &str, active: bool, p: Palette) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .h(22.0)
        .px(space::S3)
        .radius(radius::CONTROL)
        .fill(c(if active { p.accent } else { p.well }))
        .border(1.0, c(if active { p.accent } else { p.line_strong }))
        .child(
            text(label)
                .font(status_style())
                .color(c(if active { p.on_accent } else { p.text })),
        )
}

fn srgb_color(rgba: [f32; 4]) -> rune::Color {
    rune::Color::srgba_u8(
        (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba[3].clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

fn rgba_hex(rgba: [f32; 4]) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}
