//! Motion Mode right inspector panel: 6 motion presets, track and easing
//! selectors, keyframe editing, live pose readout, and CSS / Framer / SwiftUI
//! animation code export.

use motion::{Easing, FramePose, MotionClip, MotionExportTarget, TrackProp};
use rune::{El, Tx, col, el, row, text};
use ui::c;
use ui::chrome::{inspector, prop_header};
use ui::control::{
    Emphasis, button, chip_style, label_style, micro_mono_style, micro_style, status_style,
    ui_style,
};
use ui::tokens::{Palette, radius, space};

/// Maximum lines rendered in the animation export preview box.
const MAX_EXPORT_LINES: usize = 36;

/// Render the live Motion Mode right inspector panel.
#[must_use]
pub(crate) fn view(s: &crate::State, p: Palette) -> El {
    let selected = s.doc.editor.selection().key();
    let clip = selected.and_then(|node| client::vector_motion::read_motion(&s.doc.editor, node));
    let pose = selected.and_then(|node| {
        client::vector_motion::evaluate_motion(&s.doc.editor, node, s.vm.motion_time_ms)
    });
    let exported = selected.and_then(|node| {
        client::vector_motion::export_motion(&s.doc.editor, node, s.vm.motion_export_target)
    });
    let copied = s
        .copied
        .as_ref()
        .is_some_and(|(which, _)| which == "motion-code");

    let sections = vec![
        header(s.vm.motion_playing, clip.is_some(), p),
        el().key("mot-rule-top").w_full().h(1.0).fill(c(p.line)),
        prop_header("mot-pre-h", "Presets", None, p),
        preset_grid(clip.as_ref().map(|c| c.name.as_str()), p),
        el().key("mot-rule-trk").w_full().h(1.0).fill(c(p.line)),
        prop_header("mot-trk-h", "Track & Easing", None, p),
        track_and_easing_section(s, clip.as_ref(), p),
        el().key("mot-rule-pose").w_full().h(1.0).fill(c(p.line)),
        prop_header("mot-pose-h", "Current Pose", None, p),
        pose_card(pose, s.vm.motion_time_ms, p),
        el().key("mot-rule-exp").w_full().h(1.0).fill(c(p.line)),
        prop_header("mot-exp-h", "Animation Code", None, p),
        export_section(s.vm.motion_export_target, exported.as_deref(), copied, p),
        el().key("mot-foot-pad").w_full().h(space::S6),
    ];

    inspector(p, sections)
}

fn header(playing: bool, has_clip: bool, p: Palette) -> El {
    row()
        .key("mot-top")
        .w_full()
        .h(40.0)
        .center_y()
        .px(space::S5)
        .gap(space::S2)
        .child(text("Motion").font(ui_style()).color(c(p.text)).grow(1.0))
        .child(
            small_btn(
                "mot-play",
                if playing { "Pause" } else { "Play" },
                playing,
                p,
            )
            .on_press(|st: &mut crate::State| st.toggle_motion_playing()),
        )
        .child(
            small_btn("mot-clear", "Clear", false, p).on_press(move |st: &mut crate::State| {
                if has_clip {
                    st.clear_node_motion();
                }
            }),
        )
}

fn preset_grid(active_name: Option<&str>, p: Palette) -> El {
    let presets = motion::all_presets();
    let mut grid = col()
        .key("mot-preset-grid")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S2);

    for (row_idx, chunk) in presets.chunks(2).enumerate() {
        let mut r = row()
            .key(format!("mot-prow-{row_idx}"))
            .w_full()
            .gap(space::S2);
        for preset in chunk {
            let on = active_name == Some(preset.name);
            let id = preset.id;
            r = r.child(
                col()
                    .key(format!("mot-pre-{}", preset.id))
                    .role("button")
                    .label(preset.name)
                    .focusable(true)
                    .grow(1.0)
                    .min_w(0.0)
                    .padding(space::S3)
                    .gap(2.0)
                    .radius(radius::CARD)
                    .fill(c(if on { p.raised } else { p.well }))
                    .border(1.0, c(if on { p.accent } else { p.line }))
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
                    .on_press(move |st: &mut crate::State| st.apply_motion_preset(id)),
            );
        }
        grid = grid.child(r);
    }
    grid
}

fn track_and_easing_section(s: &crate::State, clip: Option<&MotionClip>, p: Palette) -> El {
    let tracks: &[(TrackProp, &str)] = &[
        (TrackProp::X, "X"),
        (TrackProp::Y, "Y"),
        (TrackProp::Scale, "Scale"),
        (TrackProp::Rotation, "Rot"),
        (TrackProp::Opacity, "Opacity"),
        (TrackProp::Radius, "Radius"),
        (TrackProp::Blur, "Blur"),
    ];
    let mut track_wrap = row().key("mot-tracks").w_full().flex_wrap().gap(space::S1);
    for &(prop, label) in tracks {
        let on = s.vm.motion_track == prop;
        track_wrap = track_wrap.child(
            pill_btn(format!("mot-t-{label}"), label, on, p)
                .on_press(move |st: &mut crate::State| st.set_motion_track(prop)),
        );
    }

    let easings: &[(Easing, &str)] = &[
        (Easing::snappy_spring(), "Snappy"),
        (Easing::bouncy_spring(), "Bouncy"),
        (Easing::gentle_spring(), "Gentle"),
        (Easing::EaseOut, "Ease Out"),
        (Easing::EaseInOut, "Ease In-Out"),
        (Easing::Linear, "Linear"),
    ];
    let mut easing_wrap = row().key("mot-easings").w_full().flex_wrap().gap(space::S1);
    for &(easing, label) in easings {
        let on = s.vm.motion_easing == easing;
        easing_wrap = easing_wrap.child(
            pill_btn(format!("mot-e-{label}"), label, on, p)
                .on_press(move |st: &mut crate::State| st.set_motion_easing(easing)),
        );
    }

    let looping = clip.is_some_and(|c| c.looping);
    let actions = row()
        .key("mot-kf-actions")
        .w_full()
        .gap(space::S2)
        .child(
            small_btn("mot-kf-add", "+ Keyframe", false, p)
                .grow(1.0)
                .on_press(|st: &mut crate::State| st.add_motion_keyframe_at_playhead(None)),
        )
        .child(
            small_btn("mot-kf-rem", "- Keyframe", false, p)
                .grow(1.0)
                .on_press(|st: &mut crate::State| st.remove_motion_keyframe_at_playhead()),
        )
        .child(
            small_btn("mot-loop", "Loop", looping, p)
                .on_press(|st: &mut crate::State| st.toggle_motion_loop()),
        );

    col()
        .key("mot-trk-sec")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S3)
        .child(track_wrap)
        .child(easing_wrap)
        .child(actions)
}

fn pose_card(pose: Option<FramePose>, time_ms: f32, p: Palette) -> El {
    let pose = pose.unwrap_or_default();
    let op = pose.opacity.unwrap_or(1.0);
    let blur = pose.blur.unwrap_or(0.0);

    col()
        .key("mot-pose-wrap")
        .w_full()
        .px(space::S5)
        .pb(space::S4)
        .child(
            col()
                .key("mot-pose-card")
                .w_full()
                .padding(space::S3)
                .gap(space::S2)
                .radius(radius::CARD)
                .fill(c(p.well))
                .border(1.0, c(p.line))
                .child(
                    row()
                        .key("mot-pose-head")
                        .w_full()
                        .center_y()
                        .child(
                            text("Evaluated at playhead")
                                .font(status_style())
                                .color(c(p.text_dim))
                                .grow(1.0),
                        )
                        .child(
                            text(format!("{} ms", time_ms.round() as i64))
                                .font(chip_style())
                                .color(c(p.accent)),
                        ),
                )
                .child(pose_pair(
                    "pose-xy",
                    "dx / dy",
                    format!("{:.1}, {:.1} px", pose.dx, pose.dy),
                    p,
                ))
                .child(pose_pair(
                    "pose-sr",
                    "scale / rot",
                    format!("{:.2}x / {:.1} deg", pose.scale, pose.rotation_deg),
                    p,
                ))
                .child(pose_pair(
                    "pose-ob",
                    "opacity / blur",
                    format!("{:.0}% / {:.1} px", op * 100.0, blur),
                    p,
                )),
        )
}

fn pose_pair(key: &'static str, label: &'static str, val: String, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .center_y()
        .child(
            text(label)
                .font(status_style())
                .color(c(p.text_faint))
                .grow(1.0),
        )
        .child(text(val).font(micro_mono_style()).color(c(p.text)))
}

fn export_section(target: MotionExportTarget, code: Option<&str>, copied: bool, p: Palette) -> El {
    let targets = [
        (MotionExportTarget::CssKeyframes, "CSS"),
        (MotionExportTarget::FramerMotion, "Framer"),
        (MotionExportTarget::SwiftUI, "SwiftUI"),
    ];
    let mut tabs = row().key("mot-exp-tabs").w_full().gap(space::S2);
    for (t, label) in targets {
        let on = t == target;
        tabs = tabs.child(
            row()
                .key(format!("mot-exp-{label}"))
                .role("button")
                .label(format!("Export {label}"))
                .focusable(true)
                .grow(1.0)
                .min_w(0.0)
                .h(24.0)
                .center()
                .radius(radius::CONTROL)
                .fill(c(if on { p.raised } else { p.well }))
                .border(1.0, c(if on { p.accent } else { p.line }))
                .child(text(label).font(label_style()).color(c(if on {
                    p.text
                } else {
                    p.text_dim
                })))
                .on_press(move |st: &mut crate::State| st.set_motion_export_target(t)),
        );
    }

    let mut body = col()
        .key("mot-exp-sec")
        .w_full()
        .min_w(0.0)
        .px(space::S5)
        .pb(space::S4)
        .gap(space::S3)
        .child(tabs);

    let Some(code) = code else {
        return body.child(
            col()
                .key("mot-exp-empty")
                .w_full()
                .min_w(0.0)
                .child(
                    text("Pick a preset or add keyframes to generate CSS, Framer Motion, or SwiftUI animation code.")
                        .font(status_style())
                        .color(c(p.text_faint))
                        .w_full()
                        .wrap(),
                ),
        );
    };

    let lines: Vec<&str> = code.lines().collect();
    let mut code_box = col()
        .key("mot-exp-box")
        .w_full()
        .padding(space::S3)
        .gap(2.0)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line));

    for (idx, line) in lines.iter().take(MAX_EXPORT_LINES).enumerate() {
        code_box = code_box.child(
            row()
                .key(format!("ml-{idx}"))
                .w_full()
                .gap(space::S2)
                .child(
                    col().key(format!("ml-b-{idx}")).grow(1.0).min_w(0.0).child(
                        text((*line).to_owned())
                            .font(micro_mono_style())
                            .color(c(p.text))
                            .w_full()
                            .wrap(),
                    ),
                ),
        );
    }
    if lines.len() > MAX_EXPORT_LINES {
        code_box = code_box.child(
            text(format!("+ {} more lines", lines.len() - MAX_EXPORT_LINES))
                .font(micro_mono_style())
                .color(c(p.text_faint))
                .key("ml-more"),
        );
    }

    body = body
        .child(
            row()
                .key("mot-exp-bar")
                .w_full()
                .center_y()
                .child(
                    text(format!("{} lines", lines.len()))
                        .font(micro_mono_style())
                        .color(c(p.text_faint))
                        .grow(1.0),
                )
                .child(
                    button(
                        "mot-exp-copy",
                        if copied { "Copied" } else { "Copy" },
                        Emphasis::Secondary,
                        p,
                    )
                    .on_press(|st: &mut crate::State, tx: &mut Tx| st.copy_motion_code_tx(tx)),
                ),
        )
        .child(code_box);
    body
}

fn pill_btn(key: String, label: &'static str, active: bool, p: Palette) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center()
        .h(22.0)
        .px(space::S2)
        .radius(radius::CONTROL)
        .fill(c(if active { p.accent } else { p.well }))
        .border(1.0, c(if active { p.accent } else { p.line }))
        .child(text(label).font(micro_style()).color(c(if active {
            p.on_accent
        } else {
            p.text_dim
        })))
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
