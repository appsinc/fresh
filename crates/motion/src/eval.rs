//! Real-time per-frame motion clip and track evaluation.

use crate::clip::{MotionClip, Track, TrackProp};

/// Resolved per-frame transform and visual overrides produced by [`evaluate`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FramePose {
    /// Horizontal translation delta in pixels.
    pub dx: f32,
    /// Vertical translation delta in pixels.
    pub dy: f32,
    /// Optional width override in pixels.
    pub width: Option<f32>,
    /// Optional height override in pixels.
    pub height: Option<f32>,
    /// Rotation angle in degrees.
    pub rotation_deg: f32,
    /// Uniform scale multiplier (`1.0` in [`FramePose::identity`]).
    pub scale: f32,
    /// Optional opacity override clamped to `0.0..=1.0`.
    pub opacity: Option<f32>,
    /// Optional corner radius override in pixels.
    pub radius: Option<f32>,
    /// Optional blur radius override in pixels.
    pub blur: Option<f32>,
    /// Optional shader speed override.
    pub shader_speed: Option<f32>,
    /// Optional shader parameter 0 override.
    pub shader_param0: Option<f32>,
}

impl FramePose {
    /// Neutral identity pose (`dx: 0`, `dy: 0`, `rotation_deg: 0`, `scale: 1`,
    /// all optional overrides `None`).
    #[must_use]
    pub const fn identity() -> Self {
        Self {
            dx: 0.0,
            dy: 0.0,
            width: None,
            height: None,
            rotation_deg: 0.0,
            scale: 1.0,
            opacity: None,
            radius: None,
            blur: None,
            shader_speed: None,
            shader_param0: None,
        }
    }
}

impl Default for FramePose {
    fn default() -> Self {
        Self::identity()
    }
}

/// Evaluates `clip` at `time_ms`, applying looping wrap or non-looping clamping.
#[must_use]
pub fn evaluate(clip: &MotionClip, time_ms: f32) -> FramePose {
    let mut pose = FramePose::identity();
    if clip.tracks.is_empty() {
        return pose;
    }

    let t = resolve_clip_time(clip, time_ms);
    for track in &clip.tracks {
        if let Some(value) = sample_track(track, t) {
            apply_prop(&mut pose, track.prop, value);
        }
    }
    pose
}

/// Evaluates `clip` directly at `time_ms` without looping wrap (clamped to
/// `0..=clip.duration_ms`). Useful for sampling exact endpoint stops such as
/// `100%` during code export.
pub(crate) fn evaluate_unwrapped(clip: &MotionClip, time_ms: f32) -> FramePose {
    let mut pose = FramePose::identity();
    let dur = clip.duration_ms as f32;
    let t = if time_ms.is_finite() {
        time_ms.clamp(0.0, dur.max(0.0))
    } else {
        0.0
    };
    for track in &clip.tracks {
        if let Some(value) = sample_track(track, t) {
            apply_prop(&mut pose, track.prop, value);
        }
    }
    pose
}

/// Samples a single [`Track`] at `time_ms`.
///
/// Returns `None` if the track has no keyframes. Values before the first
/// keyframe clamp to the first keyframe; values at or after the last keyframe
/// clamp to the last keyframe.
#[must_use]
pub fn sample_track(track: &Track, time_ms: f32) -> Option<f32> {
    let kfs = &track.keyframes;
    if kfs.is_empty() {
        return None;
    }
    let fallback = track.prop.default_value();
    let clean = |v: f32| if v.is_finite() { v } else { fallback };

    if !time_ms.is_finite() || kfs.len() == 1 {
        return Some(clean(kfs[0].value));
    }

    let first = &kfs[0];
    if time_ms <= first.time_ms as f32 {
        return Some(clean(first.value));
    }

    let last = &kfs[kfs.len() - 1];
    if time_ms >= last.time_ms as f32 {
        return Some(clean(last.value));
    }

    // Binary search for the right endpoint of the active segment.
    let idx = kfs.partition_point(|k| (k.time_ms as f32) <= time_ms);
    let a = &kfs[idx.saturating_sub(1)];
    let b = &kfs[idx.min(kfs.len() - 1)];

    let span_ms = (b.time_ms.saturating_sub(a.time_ms)) as f32;
    if span_ms <= 0.0 {
        return Some(clean(b.value));
    }

    let progress = ((time_ms - a.time_ms as f32) / span_ms).clamp(0.0, 1.0);
    let duration_s = span_ms / 1000.0;
    let eased = a.easing.sample(progress, duration_s);
    let start_val = clean(a.value);
    let end_val = clean(b.value);
    let interpolated = start_val + (end_val - start_val) * eased;

    Some(if interpolated.is_finite() {
        interpolated
    } else {
        end_val
    })
}

fn resolve_clip_time(clip: &MotionClip, time_ms: f32) -> f32 {
    if !time_ms.is_finite() {
        return 0.0;
    }
    let dur = clip.duration_ms as f32;
    if dur <= 0.0 {
        return 0.0;
    }
    if clip.looping {
        time_ms.rem_euclid(dur)
    } else {
        time_ms.clamp(0.0, dur)
    }
}

fn apply_prop(pose: &mut FramePose, prop: TrackProp, value: f32) {
    match prop {
        TrackProp::X => pose.dx = value,
        TrackProp::Y => pose.dy = value,
        TrackProp::Width => pose.width = Some(value.max(0.0)),
        TrackProp::Height => pose.height = Some(value.max(0.0)),
        TrackProp::Rotation => pose.rotation_deg = value,
        TrackProp::Scale => pose.scale = value,
        TrackProp::Opacity => pose.opacity = Some(value.clamp(0.0, 1.0)),
        TrackProp::Radius => pose.radius = Some(value.max(0.0)),
        TrackProp::Blur => pose.blur = Some(value.max(0.0)),
        TrackProp::ShaderSpeed => pose.shader_speed = Some(value),
        TrackProp::ShaderParam0 => pose.shader_param0 = Some(value),
    }
}
