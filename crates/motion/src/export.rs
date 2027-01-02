//! Multi-target animation code exporters (CSS `@keyframes`, Framer Motion, SwiftUI).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::clip::{MotionClip, Track, TrackProp};
use crate::easing::{Easing, fmt_num};
use crate::eval::evaluate_unwrapped;

/// Target framework for exporting a [`MotionClip`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MotionExportTarget {
    /// Standard CSS `@keyframes` rule plus `.animate-<slug>` utility class.
    CssKeyframes,
    /// React `motion.div` snippet for Framer Motion / Motion for React.
    FramerMotion,
    /// SwiftUI view modifiers with `.animation(...)`.
    SwiftUI,
}

/// Exports `clip` for `element_name` into code for the chosen `target`.
#[must_use]
pub fn export_animation(
    clip: &MotionClip,
    element_name: &str,
    target: MotionExportTarget,
) -> String {
    let clean = clip.clamped();
    match target {
        MotionExportTarget::CssKeyframes => export_css_keyframes(&clean, element_name),
        MotionExportTarget::FramerMotion => export_framer_motion(&clean, element_name),
        MotionExportTarget::SwiftUI => export_swiftui(&clean, element_name),
    }
}

fn export_css_keyframes(clip: &MotionClip, element_name: &str) -> String {
    let slug = make_slug(element_name, &clip.name);
    let duration_s = clip.duration_ms as f32 / 1000.0;
    let timing = primary_easing(clip).css_timing();
    let iteration = if clip.looping { "infinite" } else { "1 both" };

    let mut out = String::new();
    let _ = writeln!(out, "@keyframes {slug} {{");

    let mut stops = BTreeSet::new();
    for t in clip.keyframe_times() {
        stops.insert(t.min(clip.duration_ms));
    }
    stops.insert(0);
    stops.insert(clip.duration_ms);

    let has = |p: TrackProp| clip.tracks.iter().any(|t| t.prop == p);
    let has_x = has(TrackProp::X);
    let has_y = has(TrackProp::Y);
    let has_rot = has(TrackProp::Rotation);
    let has_scale = has(TrackProp::Scale);

    for t_ms in stops {
        let pct = (t_ms as f32 / clip.duration_ms as f32 * 100.0).clamp(0.0, 100.0);
        let pose = evaluate_unwrapped(clip, t_ms as f32);
        let mut decls = Vec::new();

        let mut transforms = Vec::new();
        if has_x || has_y {
            transforms.push(format!(
                "translate({}px, {}px)",
                fmt_num(pose.dx),
                fmt_num(pose.dy)
            ));
        }
        if has_rot {
            transforms.push(format!("rotate({}deg)", fmt_num(pose.rotation_deg)));
        }
        if has_scale {
            transforms.push(format!("scale({})", fmt_num(pose.scale)));
        }
        if !transforms.is_empty() {
            decls.push(format!("transform: {};", transforms.join(" ")));
        }

        if let Some(w) = pose.width {
            decls.push(format!("width: {}px;", fmt_num(w)));
        }
        if let Some(h) = pose.height {
            decls.push(format!("height: {}px;", fmt_num(h)));
        }
        if let Some(op) = pose.opacity {
            decls.push(format!("opacity: {};", fmt_num(op)));
        }
        if let Some(r) = pose.radius {
            decls.push(format!("border-radius: {}px;", fmt_num(r)));
        }
        if let Some(b) = pose.blur {
            decls.push(format!("filter: blur({}px);", fmt_num(b)));
        }
        if let Some(s) = pose.shader_speed {
            decls.push(format!("--shader-speed: {};", fmt_num(s)));
        }
        if let Some(p0) = pose.shader_param0 {
            decls.push(format!("--shader-param-0: {};", fmt_num(p0)));
        }

        let _ = writeln!(out, "  {}% {{", fmt_num(pct));
        for decl in decls {
            let _ = writeln!(out, "    {decl}");
        }
        let _ = writeln!(out, "  }}");
    }

    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
    let _ = writeln!(out, ".animate-{slug} {{");
    let _ = writeln!(
        out,
        "  animation: {slug} {}s {timing} {iteration};",
        fmt_num(duration_s)
    );
    let _ = writeln!(out, "}}");
    out
}

fn export_framer_motion(clip: &MotionClip, element_name: &str) -> String {
    let mut initial_fields = Vec::new();
    let mut animate_fields = Vec::new();
    let mut has_multi_kf = false;

    for track in &clip.tracks {
        let Some((key, is_blur)) = framer_prop_key(track.prop) else {
            continue;
        };
        if track.keyframes.is_empty() {
            continue;
        }
        let first = track.keyframes[0].value;
        initial_fields.push(format!("{key}: {}", fmt_framer_value(first, is_blur)));

        if track.keyframes.len() <= 2 {
            let last = track.keyframes[track.keyframes.len() - 1].value;
            animate_fields.push(format!("{key}: {}", fmt_framer_value(last, is_blur)));
        } else {
            has_multi_kf = true;
            let vals: Vec<String> = track
                .keyframes
                .iter()
                .map(|kf| fmt_framer_value(kf.value, is_blur))
                .collect();
            animate_fields.push(format!("{key}: [{}]", vals.join(", ")));
        }
    }

    let duration_s = clip.duration_ms as f32 / 1000.0;
    let easing = primary_easing(clip);
    let mut transition_fields = Vec::new();

    match easing {
        Easing::Spring {
            stiffness,
            damping,
            mass,
        } if !has_multi_kf => {
            transition_fields.push("type: \"spring\"".to_owned());
            transition_fields.push(format!("stiffness: {}", fmt_num(stiffness)));
            transition_fields.push(format!("damping: {}", fmt_num(damping)));
            transition_fields.push(format!("mass: {}", fmt_num(mass)));
        }
        Easing::Spring {
            stiffness,
            damping,
            mass,
        } => {
            transition_fields.push("type: \"spring\"".to_owned());
            transition_fields.push(format!("stiffness: {}", fmt_num(stiffness)));
            transition_fields.push(format!("damping: {}", fmt_num(damping)));
            transition_fields.push(format!("mass: {}", fmt_num(mass)));
            transition_fields.push(format!("duration: {}", fmt_num(duration_s)));
        }
        Easing::Linear => {
            transition_fields.push(format!("duration: {}", fmt_num(duration_s)));
            transition_fields.push("ease: \"linear\"".to_owned());
        }
        Easing::EaseIn => {
            transition_fields.push(format!("duration: {}", fmt_num(duration_s)));
            transition_fields.push("ease: \"easeIn\"".to_owned());
        }
        Easing::EaseOut => {
            transition_fields.push(format!("duration: {}", fmt_num(duration_s)));
            transition_fields.push("ease: \"easeOut\"".to_owned());
        }
        Easing::EaseInOut => {
            transition_fields.push(format!("duration: {}", fmt_num(duration_s)));
            transition_fields.push("ease: \"easeInOut\"".to_owned());
        }
        Easing::CubicBezier(x1, y1, x2, y2) => {
            transition_fields.push(format!("duration: {}", fmt_num(duration_s)));
            transition_fields.push(format!(
                "ease: [{}, {}, {}, {}]",
                fmt_num(x1),
                fmt_num(y1),
                fmt_num(x2),
                fmt_num(y2)
            ));
        }
        Easing::StepEnd => {
            transition_fields.push(format!("duration: {}", fmt_num(duration_s)));
            transition_fields.push("ease: [1, 0, 1, 0]".to_owned());
        }
    }

    if clip.looping {
        transition_fields.push("repeat: Infinity".to_owned());
        transition_fields.push("repeatType: \"loop\"".to_owned());
    }

    let label = if element_name.trim().is_empty() {
        clip.name.as_str()
    } else {
        element_name.trim()
    };

    let mut out = String::new();
    let _ = writeln!(out, "// {label} ({})", clip.name);
    let _ = writeln!(out, "<motion.div");
    let _ = writeln!(out, "  initial={{{{ {} }}}}", initial_fields.join(", "));
    let _ = writeln!(out, "  animate={{{{ {} }}}}", animate_fields.join(", "));
    let _ = writeln!(
        out,
        "  transition={{{{ {} }}}}",
        transition_fields.join(", ")
    );
    let _ = writeln!(out, "/>");
    out
}

fn export_swiftui(clip: &MotionClip, element_name: &str) -> String {
    let view_name = make_swift_ident(element_name, &clip.name);
    let track_pair = |prop: TrackProp| -> Option<(f32, f32)> {
        clip.tracks.iter().find(|t| t.prop == prop).and_then(|t| {
            let first = t.keyframes.first()?.value;
            let last = peak_or_end_value(t);
            Some((first, last))
        })
    };

    let mut modifiers = Vec::new();

    if let (Some(w), Some(h)) = (track_pair(TrackProp::Width), track_pair(TrackProp::Height)) {
        modifiers.push(format!(
            ".frame(width: isAnimating ? {} : {}, height: isAnimating ? {} : {})",
            fmt_num(w.1),
            fmt_num(w.0),
            fmt_num(h.1),
            fmt_num(h.0)
        ));
    } else if let Some((w0, w1)) = track_pair(TrackProp::Width) {
        modifiers.push(format!(
            ".frame(width: isAnimating ? {} : {})",
            fmt_num(w1),
            fmt_num(w0)
        ));
    } else if let Some((h0, h1)) = track_pair(TrackProp::Height) {
        modifiers.push(format!(
            ".frame(height: isAnimating ? {} : {})",
            fmt_num(h1),
            fmt_num(h0)
        ));
    }

    let x_pair = track_pair(TrackProp::X);
    let y_pair = track_pair(TrackProp::Y);
    if x_pair.is_some() || y_pair.is_some() {
        let (x0, x1) = x_pair.unwrap_or((0.0, 0.0));
        let (y0, y1) = y_pair.unwrap_or((0.0, 0.0));
        modifiers.push(format!(
            ".offset(x: isAnimating ? {} : {}, y: isAnimating ? {} : {})",
            fmt_num(x1),
            fmt_num(x0),
            fmt_num(y1),
            fmt_num(y0)
        ));
    }

    if let Some((s0, s1)) = track_pair(TrackProp::Scale) {
        modifiers.push(format!(
            ".scaleEffect(isAnimating ? {} : {})",
            fmt_num(s1),
            fmt_num(s0)
        ));
    }

    if let Some((r0, r1)) = track_pair(TrackProp::Rotation) {
        modifiers.push(format!(
            ".rotationEffect(.degrees(isAnimating ? {} : {}))",
            fmt_num(r1),
            fmt_num(r0)
        ));
    }

    if let Some((o0, o1)) = track_pair(TrackProp::Opacity) {
        modifiers.push(format!(
            ".opacity(isAnimating ? {} : {})",
            fmt_num(o1.clamp(0.0, 1.0)),
            fmt_num(o0.clamp(0.0, 1.0))
        ));
    }

    if let Some((c0, c1)) = track_pair(TrackProp::Radius) {
        modifiers.push(format!(
            ".clipShape(RoundedRectangle(cornerRadius: isAnimating ? {} : {}))",
            fmt_num(c1.max(0.0)),
            fmt_num(c0.max(0.0))
        ));
    }

    if let Some((b0, b1)) = track_pair(TrackProp::Blur) {
        modifiers.push(format!(
            ".blur(radius: isAnimating ? {} : {})",
            fmt_num(b1.max(0.0)),
            fmt_num(b0.max(0.0))
        ));
    }

    let duration_s = clip.duration_ms as f32 / 1000.0;
    let easing = primary_easing(clip);
    let base_anim = match easing {
        Easing::Spring { .. } => {
            let (resp, damp) = easing.swiftui_spring_params().unwrap_or((0.35, 0.72));
            format!(
                ".spring(response: {}, dampingFraction: {})",
                fmt_num(resp),
                fmt_num(damp)
            )
        }
        Easing::Linear => format!(".linear(duration: {})", fmt_num(duration_s)),
        Easing::EaseIn => format!(".easeIn(duration: {})", fmt_num(duration_s)),
        Easing::EaseOut => format!(".easeOut(duration: {})", fmt_num(duration_s)),
        Easing::EaseInOut => format!(".easeInOut(duration: {})", fmt_num(duration_s)),
        Easing::CubicBezier(x1, y1, x2, y2) => format!(
            ".timingCurve({}, {}, {}, {}, duration: {})",
            fmt_num(x1),
            fmt_num(y1),
            fmt_num(x2),
            fmt_num(y2),
            fmt_num(duration_s)
        ),
        Easing::StepEnd => format!(".linear(duration: {})", fmt_num(duration_s)),
    };

    let anim_expr = if clip.looping {
        format!("{base_anim}.repeatForever(autoreverses: true)")
    } else {
        base_anim
    };
    modifiers.push(format!(".animation({anim_expr}, value: isAnimating)"));

    let mut out = String::new();
    let _ = writeln!(out, "// {view_name} ({})", clip.name);
    let _ = writeln!(out, "{view_name}()");
    for m in modifiers {
        let _ = writeln!(out, "    {m}");
    }
    let _ = writeln!(out, "    .onAppear {{ isAnimating = true }}");
    out
}

/// For 2-keyframe tracks returns the end value; for looping 3+-keyframe tracks
/// where start == end (e.g. `0 -> -10 -> 0`), returns the midpoint peak so a
/// SwiftUI `autoreverses: true` modifier animates meaningfully.
fn peak_or_end_value(track: &Track) -> f32 {
    let first = track.keyframes[0].value;
    let last = track.keyframes[track.keyframes.len() - 1].value;
    if track.keyframes.len() > 2 && (first - last).abs() < 1e-4 {
        track
            .keyframes
            .iter()
            .max_by(|a, b| (a.value - first).abs().total_cmp(&(b.value - first).abs()))
            .map_or(last, |k| k.value)
    } else {
        last
    }
}

fn primary_easing(clip: &MotionClip) -> Easing {
    clip.tracks
        .iter()
        .find_map(|t| t.keyframes.first().map(|k| k.easing))
        .unwrap_or(Easing::EaseOut)
}

fn framer_prop_key(prop: TrackProp) -> Option<(&'static str, bool)> {
    match prop {
        TrackProp::X => Some(("x", false)),
        TrackProp::Y => Some(("y", false)),
        TrackProp::Width => Some(("width", false)),
        TrackProp::Height => Some(("height", false)),
        TrackProp::Rotation => Some(("rotate", false)),
        TrackProp::Scale => Some(("scale", false)),
        TrackProp::Opacity => Some(("opacity", false)),
        TrackProp::Radius => Some(("borderRadius", false)),
        TrackProp::Blur => Some(("filter", true)),
        TrackProp::ShaderSpeed | TrackProp::ShaderParam0 => None,
    }
}

fn fmt_framer_value(value: f32, is_blur: bool) -> String {
    if is_blur {
        format!("\"blur({}px)\"", fmt_num(value.max(0.0)))
    } else {
        fmt_num(value)
    }
}

fn make_slug(element_name: &str, clip_name: &str) -> String {
    let source = if element_name.trim().is_empty() {
        clip_name
    } else {
        element_name
    };
    let mut slug = String::new();
    let mut prev_dash = true;
    for ch in source.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "motion".to_owned()
    } else if slug.starts_with(|c: char| c.is_ascii_digit()) {
        format!("el-{slug}")
    } else {
        slug
    }
}

fn make_swift_ident(element_name: &str, clip_name: &str) -> String {
    let source = if element_name.trim().is_empty() {
        clip_name
    } else {
        element_name
    };
    let mut ident = String::new();
    let mut cap_next = true;
    for ch in source.chars() {
        if ch.is_ascii_alphanumeric() {
            if cap_next {
                ident.push(ch.to_ascii_uppercase());
                cap_next = false;
            } else {
                ident.push(ch);
            }
        } else {
            cap_next = true;
        }
    }
    if ident.is_empty() || ident.starts_with(|c: char| c.is_ascii_digit()) {
        format!("MotionView{ident}")
    } else {
        ident
    }
}
