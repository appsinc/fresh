//! Photo Mode right inspector panel: live RGB + Luma histogram, 8 film and
//! editorial presets, non-destructive Light/Color/Effects grading sliders,
//! before/after comparator toggle, and crop aspect / straighten controls.

use photo::{AspectPreset, Histogram, PhotoGrade};
use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{inspector, prop_header};
use ui::control::{label_style, micro_mono_style, mono_label_style, status_style, ui_style};
use ui::tokens::{Palette, radius, space};

/// Render the Photo Mode inspector panel for the active selection.
#[must_use]
pub(crate) fn view(s: &crate::State, p: Palette) -> El {
    let selected = s.doc.editor.selection().key();
    let grade = selected
        .map(|node| client::creative::read_photo_grade(&s.doc.editor, node))
        .unwrap_or_default();
    let hist = compute_histogram(s, selected, &grade);

    let sections = vec![
        header(grade.before_after.is_some(), !grade.is_identity(), p),
        el().key("ph-rule-top").w_full().h(1.0).fill(c(p.line)),
        histogram_card(&hist, p),
        prop_header("ph-presets-h", "Film & Editorial", None, p),
        presets_grid(grade.preset.as_deref(), p),
        el().key("ph-rule-light").w_full().h(1.0).fill(c(p.line)),
        prop_header("ph-light-h", "Light", None, p),
        slider_group(
            "ph-light",
            &[
                (
                    "exposure",
                    "Exposure",
                    grade.exposure,
                    -5.0,
                    5.0,
                    0.25,
                    true,
                ),
                (
                    "contrast",
                    "Contrast",
                    grade.contrast,
                    -100.0,
                    100.0,
                    5.0,
                    false,
                ),
                (
                    "highlights",
                    "Highlights",
                    grade.highlights,
                    -100.0,
                    100.0,
                    5.0,
                    false,
                ),
                (
                    "shadows",
                    "Shadows",
                    grade.shadows,
                    -100.0,
                    100.0,
                    5.0,
                    false,
                ),
                ("whites", "Whites", grade.whites, -100.0, 100.0, 5.0, false),
                ("blacks", "Blacks", grade.blacks, -100.0, 100.0, 5.0, false),
            ],
            p,
        ),
        el().key("ph-rule-color").w_full().h(1.0).fill(c(p.line)),
        prop_header("ph-color-h", "Color", None, p),
        slider_group(
            "ph-color",
            &[
                (
                    "temperature",
                    "Temp",
                    grade.temperature,
                    -100.0,
                    100.0,
                    5.0,
                    false,
                ),
                ("tint", "Tint", grade.tint, -100.0, 100.0, 5.0, false),
                (
                    "vibrance",
                    "Vibrance",
                    grade.vibrance,
                    -100.0,
                    100.0,
                    5.0,
                    false,
                ),
                (
                    "saturation",
                    "Saturation",
                    grade.saturation,
                    -100.0,
                    100.0,
                    5.0,
                    false,
                ),
                ("hue", "Hue", grade.hue, -180.0, 180.0, 5.0, false),
            ],
            p,
        ),
        el().key("ph-rule-fx").w_full().h(1.0).fill(c(p.line)),
        prop_header("ph-fx-h", "Effects", None, p),
        slider_group(
            "ph-fx",
            &[
                (
                    "clarity",
                    "Clarity",
                    grade.clarity,
                    -100.0,
                    100.0,
                    5.0,
                    false,
                ),
                ("sharpen", "Sharpen", grade.sharpen, 0.0, 100.0, 5.0, false),
                (
                    "vignette",
                    "Vignette",
                    grade.vignette,
                    -100.0,
                    100.0,
                    5.0,
                    false,
                ),
                ("grain", "Grain", grade.grain, 0.0, 100.0, 5.0, false),
                ("fade", "Fade", grade.fade, 0.0, 100.0, 5.0, false),
            ],
            p,
        ),
        el().key("ph-rule-crop").w_full().h(1.0).fill(c(p.line)),
        prop_header("ph-crop-h", "Crop & Straighten", None, p),
        crop_section(&grade, p),
        el().key("ph-foot-pad").w_full().h(space::S6),
    ];

    inspector(p, sections)
}

fn header(split_on: bool, has_grade: bool, p: Palette) -> El {
    row()
        .key("ph-top")
        .w_full()
        .h(40.0)
        .center_y()
        .px(space::S5)
        .gap(space::S2)
        .child(text("Photo").font(ui_style()).color(c(p.text)).grow(1.0))
        .child(
            small_btn("photo-split", "Split \\", split_on, p)
                .on_press(|st: &mut crate::State| st.toggle_photo_before_after()),
        )
        .child(small_btn("photo-reset", "Reset", false, p).on_press(
            move |st: &mut crate::State| {
                if has_grade {
                    st.reset_node_photo_grade();
                }
            },
        ))
}

fn compute_histogram(
    s: &crate::State,
    selected: Option<crdt::NodeId>,
    grade: &PhotoGrade,
) -> Histogram {
    // Try to read decoded RGBA pixels from the selected layer's image fill.
    if let Some(node) = selected {
        let library = client::component::library(&s.doc.editor);
        let theme = crate::document::theme(&s.doc.editor);
        if let Some(fill) =
            client::image::fill_with(&s.doc.editor, node, s.selection_active(), &library, &theme)
            && let Some(asset) = s.assets.decoded_by_name(&fill.asset)
        {
            return graded_histogram(&asset.pixels, asset.width, asset.height, grade);
        }
    }
    // Deterministic studio test gradient when no decoded image is selected.
    let (w, h) = (32u32, 20u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let v = y as f32 / (h - 1) as f32;
        for x in 0..w {
            let u = x as f32 / (w - 1) as f32;
            let r = ((0.12 + 0.78 * u * (1.0 - 0.3 * v)) * 255.0) as u8;
            let g = ((0.18 + 0.56 * (1.0 - (u - 0.5).abs() * 1.4) + 0.2 * v) * 255.0) as u8;
            let b = ((0.22 + 0.68 * (1.0 - u) + 0.1 * v) * 255.0) as u8;
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    graded_histogram(&rgba, w, h, grade)
}

fn graded_histogram(pixels: &[u8], w: u32, h: u32, grade: &PhotoGrade) -> Histogram {
    let total = (w as usize).saturating_mul(h as usize);
    if total == 0 || pixels.len() < total * 4 {
        return Histogram::empty();
    }
    // Downsample stride so histogram computation stays sub-millisecond for any image size.
    let stride = (total / 1024).max(1);
    let mut sampled = Vec::with_capacity((total / stride + 1) * 4);
    let mut idx = 0usize;
    while idx < total {
        let off = idx * 4;
        let px = [
            f32::from(pixels[off]) / 255.0,
            f32::from(pixels[off + 1]) / 255.0,
            f32::from(pixels[off + 2]) / 255.0,
            f32::from(pixels[off + 3]) / 255.0,
        ];
        let x = (idx % w.max(1) as usize) as f32 / w.max(1) as f32;
        let y = (idx / w.max(1) as usize) as f32 / h.max(1) as f32;
        let out = photo::grade_pixel_cpu(px, [x, y], grade);
        sampled.push((out[0].clamp(0.0, 1.0) * 255.0).round() as u8);
        sampled.push((out[1].clamp(0.0, 1.0) * 255.0).round() as u8);
        sampled.push((out[2].clamp(0.0, 1.0) * 255.0).round() as u8);
        sampled.push((out[3].clamp(0.0, 1.0) * 255.0).round() as u8);
        idx += stride;
    }
    Histogram::from_rgba(&sampled)
}

fn histogram_card(hist: &Histogram, p: Palette) -> El {
    let mut bars = row()
        .key("ph-hist-bars")
        .w_full()
        .h(56.0)
        .gap(1.0)
        .pt(space::S2)
        .px(space::S2);

    // Downsample 64 bins into 32 crisp vertical bars.
    for i in 0..32usize {
        let b0 = i * 2;
        let b1 = b0 + 1;
        let r_h = ((hist.r[b0] + hist.r[b1]) * 0.5).clamp(0.0, 1.0);
        let g_h = ((hist.g[b0] + hist.g[b1]) * 0.5).clamp(0.0, 1.0);
        let b_h = ((hist.b[b0] + hist.b[b1]) * 0.5).clamp(0.0, 1.0);
        let l_h = ((hist.luma[b0] + hist.luma[b1]) * 0.5).clamp(0.0, 1.0);
        let peak = l_h.max(r_h.max(g_h).max(b_h));
        let bar_px = (peak * 48.0).round().max(1.0);
        let sum = (r_h + g_h + b_h).max(0.001);
        let tint = rune::Color::srgba_u8(
            ((r_h / sum * 2.2).clamp(0.28, 0.96) * 255.0) as u8,
            ((g_h / sum * 2.2).clamp(0.28, 0.96) * 255.0) as u8,
            ((b_h / sum * 2.2).clamp(0.28, 0.96) * 255.0) as u8,
            215,
        );
        bars = bars.child(
            col()
                .key(format!("ph-hb-{i}"))
                .grow(1.0)
                .h_full()
                .child(el().key("sp").grow(1.0))
                .child(el().key("bar").w_full().h(bar_px).radius(1.0).fill(tint)),
        );
    }

    col()
        .key("ph-hist-wrap")
        .w_full()
        .px(space::S5)
        .py(space::S4)
        .gap(space::S2)
        .child(
            col()
                .key("ph-hist-card")
                .w_full()
                .radius(radius::CARD)
                .fill(c(p.well))
                .border(1.0, c(p.line))
                .child(bars),
        )
        .child(
            row()
                .key("ph-hist-clips")
                .w_full()
                .center_y()
                .child(
                    text(format!("Shadows {:.1}%", hist.shadow_clip_pct))
                        .font(micro_mono_style())
                        .color(c(p.text_faint))
                        .grow(1.0),
                )
                .child(
                    text(format!("Highlights {:.1}%", hist.highlight_clip_pct))
                        .font(micro_mono_style())
                        .color(c(p.text_faint)),
                ),
        )
}

fn presets_grid(active: Option<&str>, p: Palette) -> El {
    let presets = photo::all_presets();
    let mut grid = col()
        .key("ph-presets")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S2);

    for (row_idx, pair) in presets.chunks(2).enumerate() {
        let mut r = row()
            .key(format!("ph-pr-{row_idx}"))
            .w_full()
            .gap(space::S2);
        for preset in pair {
            let on = active == Some(preset.id);
            let id = preset.id;
            r = r.child(
                row()
                    .key(format!("ph-preset-{id}"))
                    .role("button")
                    .label(preset.name)
                    .focusable(true)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(26.0)
                    .center_y()
                    .px(space::S3)
                    .radius(radius::CONTROL)
                    .fill(c(if on { p.raised } else { p.well }))
                    .border(1.0, c(if on { p.accent } else { p.line }))
                    .child(
                        text(preset.name)
                            .font(label_style())
                            .color(c(if on { p.text } else { p.text_dim }))
                            .clip_soft(0.0),
                    )
                    .on_press(move |st: &mut crate::State| st.apply_photo_preset(id)),
            );
        }
        grid = grid.child(r);
    }
    grid
}

type SliderRowSpec = (&'static str, &'static str, f32, f32, f32, f32, bool);

fn slider_group(key: &'static str, specs: &[SliderRowSpec], p: Palette) -> El {
    let mut group = col()
        .key(key)
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S2);

    for &(field, label, value, min, max, step, is_float) in specs {
        let span = (max - min).max(f32::EPSILON);
        let frac = ((value - min) / span).clamp(0.0, 1.0);
        let formatted = if is_float {
            format!("{value:+.2}")
        } else {
            format!("{:+.0}", value.round())
        };
        group = group.child(
            col()
                .key(format!("ph-s-{field}"))
                .w_full()
                .gap(2.0)
                .child(
                    row()
                        .key(format!("ph-sh-{field}"))
                        .w_full()
                        .center_y()
                        .child(
                            text(label)
                                .font(status_style())
                                .color(c(p.text_dim))
                                .grow(1.0),
                        )
                        .child(text(formatted).font(mono_label_style()).color(c(
                            if value.abs() > 1e-4 {
                                p.text
                            } else {
                                p.text_faint
                            },
                        ))),
                )
                .child(
                    row()
                        .key(format!("ph-sb-{field}"))
                        .w_full()
                        .center_y()
                        .gap(space::S2)
                        .child(step_btn(format!("ph-dec-{field}"), "-", p).on_press(
                            move |st: &mut crate::State| st.nudge_photo_field(field, -step),
                        ))
                        .child(fill_bar(format!("ph-bar-{field}"), frac, p))
                        .child(step_btn(format!("ph-inc-{field}"), "+", p).on_press(
                            move |st: &mut crate::State| st.nudge_photo_field(field, step),
                        )),
                ),
        );
    }
    group
}

fn crop_section(grade: &PhotoGrade, p: Palette) -> El {
    let active_aspect = grade.crop.map_or(AspectPreset::Free, |c| c.aspect);
    let angle = grade.crop.map_or(0.0, |c| c.angle_deg);
    let aspects = [
        AspectPreset::Free,
        AspectPreset::Square1x1,
        AspectPreset::Classic4x3,
        AspectPreset::Photo3x2,
        AspectPreset::Wide16x9,
        AspectPreset::Portrait4x5,
        AspectPreset::Story9x16,
    ];

    let mut pills = row()
        .key("ph-aspect-pills")
        .w_full()
        .flex_wrap()
        .gap(space::S2);
    for aspect in aspects {
        let on = aspect == active_aspect;
        pills = pills.child(
            small_btn(&format!("ph-asp-{}", aspect.label()), aspect.label(), on, p)
                .on_press(move |st: &mut crate::State| st.set_photo_crop_aspect(aspect)),
        );
    }

    col()
        .key("ph-crop")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S3)
        .child(pills)
        .child(
            row()
                .key("ph-straighten")
                .w_full()
                .center_y()
                .gap(space::S2)
                .child(
                    text("Straighten")
                        .font(status_style())
                        .color(c(p.text_dim))
                        .grow(1.0),
                )
                .child(
                    step_btn("ph-ang-dec".to_owned(), "-", p)
                        .on_press(|st: &mut crate::State| st.nudge_photo_field("straighten", -1.0)),
                )
                .child(
                    text(format!("{:+.0} deg", angle.round()))
                        .font(mono_label_style())
                        .color(c(p.text)),
                )
                .child(
                    step_btn("ph-ang-inc".to_owned(), "+", p)
                        .on_press(|st: &mut crate::State| st.nudge_photo_field("straighten", 1.0)),
                ),
        )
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
