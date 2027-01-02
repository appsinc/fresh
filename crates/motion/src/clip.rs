//! Keyframe timeline clip, track, and `data-motion` JSON codec.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::MotionError;
use crate::easing::Easing;

/// Document CRDT property key for serialized motion clips.
pub const PROP_KEY: &str = "prop:motion";

/// JSX attribute name carrying a serialized motion clip.
pub const ATTR_NAME: &str = "data-motion";

/// Minimum allowed playback frame rate.
pub const MIN_FPS: u32 = 1;

/// Maximum allowed playback frame rate.
pub const MAX_FPS: u32 = 240;

/// Minimum allowed clip duration in milliseconds.
pub const MIN_DURATION_MS: u32 = 50;

/// Maximum allowed clip duration in milliseconds (10 minutes).
pub const MAX_DURATION_MS: u32 = 600_000;

/// Animatable node property driven by a timeline track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TrackProp {
    /// Horizontal offset delta in pixels.
    X,
    /// Vertical offset delta in pixels.
    Y,
    /// Element width in pixels.
    Width,
    /// Element height in pixels.
    Height,
    /// Rotation angle in degrees.
    Rotation,
    /// Uniform scale multiplier (`1.0` is identity).
    Scale,
    /// Element opacity (`0.0..=1.0`).
    Opacity,
    /// Corner radius in pixels.
    Radius,
    /// Gaussian blur radius in pixels.
    Blur,
    /// Live shader animation speed multiplier.
    ShaderSpeed,
    /// First numeric shader parameter slot.
    ShaderParam0,
}

const ALL_PROPS: &[TrackProp] = &[
    TrackProp::X,
    TrackProp::Y,
    TrackProp::Width,
    TrackProp::Height,
    TrackProp::Rotation,
    TrackProp::Scale,
    TrackProp::Opacity,
    TrackProp::Radius,
    TrackProp::Blur,
    TrackProp::ShaderSpeed,
    TrackProp::ShaderParam0,
];

impl TrackProp {
    /// Human-readable property label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Width => "Width",
            Self::Height => "Height",
            Self::Rotation => "Rotation",
            Self::Scale => "Scale",
            Self::Opacity => "Opacity",
            Self::Radius => "Radius",
            Self::Blur => "Blur",
            Self::ShaderSpeed => "Shader Speed",
            Self::ShaderParam0 => "Shader Param 0",
        }
    }

    /// Display unit suffix for inspector fields.
    #[must_use]
    pub const fn unit(self) -> &'static str {
        match self {
            Self::X | Self::Y | Self::Width | Self::Height | Self::Radius | Self::Blur => "px",
            Self::Rotation => "deg",
            Self::Scale | Self::ShaderSpeed => "x",
            Self::Opacity | Self::ShaderParam0 => "",
        }
    }

    /// Neutral default value for a newly added keyframe.
    #[must_use]
    pub const fn default_value(self) -> f32 {
        match self {
            Self::X | Self::Y | Self::Rotation | Self::Radius | Self::Blur | Self::ShaderParam0 => {
                0.0
            }
            Self::Width | Self::Height => 100.0,
            Self::Scale | Self::Opacity | Self::ShaderSpeed => 1.0,
        }
    }

    /// All supported animatable properties in canonical order.
    #[must_use]
    pub const fn all() -> &'static [Self] {
        ALL_PROPS
    }
}

/// A single timestamped keyframe on a [`Track`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// Timestamp in milliseconds from the start of the clip.
    pub time_ms: u32,
    /// Property value at `time_ms`.
    pub value: f32,
    /// Easing curve governing the segment leaving this keyframe toward the next.
    pub easing: Easing,
}

impl Keyframe {
    /// Creates a new keyframe with the given time, value, and outgoing easing.
    #[must_use]
    pub const fn new(time_ms: u32, value: f32, easing: Easing) -> Self {
        Self {
            time_ms,
            value,
            easing,
        }
    }
}

/// An ordered sequence of keyframes animating one [`TrackProp`].
///
/// Keyframes are maintained sorted by `time_ms` with at most one keyframe per
/// timestamp.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Target property driven by this track.
    pub prop: TrackProp,
    /// Keyframes sorted by `time_ms` with unique timestamps.
    pub keyframes: Vec<Keyframe>,
}

impl Track {
    /// Creates a normalized track (sorted by `time_ms`, deduplicated).
    #[must_use]
    pub fn new(prop: TrackProp, keyframes: Vec<Keyframe>) -> Self {
        let mut track = Self { prop, keyframes };
        track.normalize();
        track
    }

    /// Inserts or replaces a keyframe at `kf.time_ms`, preserving sort order.
    pub fn upsert(&mut self, mut kf: Keyframe) {
        if !kf.value.is_finite() {
            kf.value = self.prop.default_value();
        }
        if let Some(existing) = self.keyframes.iter_mut().find(|k| k.time_ms == kf.time_ms) {
            *existing = kf;
        } else {
            self.keyframes.push(kf);
            self.keyframes.sort_by_key(|k| k.time_ms);
        }
    }

    /// Removes the keyframe at `time_ms`, returning `true` if one was removed.
    pub fn remove(&mut self, time_ms: u32) -> bool {
        let before = self.keyframes.len();
        self.keyframes.retain(|k| k.time_ms != time_ms);
        self.keyframes.len() != before
    }

    /// Sorts keyframes by `time_ms`, deduplicates matching timestamps (keeping
    /// the last entry), and replaces non-finite values with the property default.
    pub fn normalize(&mut self) {
        let fallback = self.prop.default_value();
        for kf in &mut self.keyframes {
            if !kf.value.is_finite() {
                kf.value = fallback;
            }
        }
        self.keyframes.sort_by_key(|k| k.time_ms);
        let mut deduped: Vec<Keyframe> = Vec::with_capacity(self.keyframes.len());
        for kf in self.keyframes.drain(..) {
            if let Some(last) = deduped.last_mut()
                && last.time_ms == kf.time_ms
            {
                *last = kf;
            } else {
                deduped.push(kf);
            }
        }
        self.keyframes = deduped;
    }
}

/// Complete keyframe motion clip attached to a design node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionClip {
    /// Human-readable clip name.
    pub name: String,
    /// Total clip duration in milliseconds (`50..=600_000`).
    pub duration_ms: u32,
    /// Target playback frame rate (`1..=240`).
    pub fps: u32,
    /// Whether playback wraps back to `0` upon reaching `duration_ms`.
    pub looping: bool,
    /// Whether the clip starts playing automatically when mounted.
    pub autoplay: bool,
    /// Animated property tracks.
    pub tracks: Vec<Track>,
}

impl Default for MotionClip {
    fn default() -> Self {
        Self {
            name: "Entrance".to_owned(),
            duration_ms: 1200,
            fps: 60,
            looping: true,
            autoplay: true,
            tracks: Vec::new(),
        }
    }
}

impl MotionClip {
    /// Inserts or replaces a keyframe on `prop`'s track, creating the track if
    /// needed and keeping keyframes sorted and deduplicated by `time_ms`.
    pub fn upsert_keyframe(&mut self, prop: TrackProp, kf: Keyframe) {
        if let Some(track) = self.tracks.iter_mut().find(|t| t.prop == prop) {
            track.upsert(kf);
        } else {
            let mut track = Track {
                prop,
                keyframes: Vec::with_capacity(1),
            };
            track.upsert(kf);
            self.tracks.push(track);
        }
    }

    /// Removes the keyframe at `time_ms` from `prop`'s track. Empty tracks are
    /// pruned automatically. Returns `true` if a keyframe was removed.
    pub fn remove_keyframe(&mut self, prop: TrackProp, time_ms: u32) -> bool {
        let mut removed = false;
        if let Some(track) = self.tracks.iter_mut().find(|t| t.prop == prop) {
            removed = track.remove(time_ms);
        }
        if removed {
            self.tracks.retain(|t| !t.keyframes.is_empty());
        }
        removed
    }

    /// Removes all keyframes for `prop`.
    pub fn clear_track(&mut self, prop: TrackProp) {
        self.tracks.retain(|t| t.prop != prop);
    }

    /// Returns all unique keyframe timestamps across every track, sorted ascending.
    #[must_use]
    pub fn keyframe_times(&self) -> Vec<u32> {
        let mut times = BTreeSet::new();
        for track in &self.tracks {
            for kf in &track.keyframes {
                times.insert(kf.time_ms);
            }
        }
        times.into_iter().collect()
    }

    /// Returns `true` when the clip has no keyframes on any track.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tracks.iter().all(|t| t.keyframes.is_empty())
    }

    /// Returns a clamped and normalized copy of this clip (`fps` in `1..=240`,
    /// `duration_ms` in `50..=600_000`, sorted deduplicated keyframes, merged
    /// duplicate tracks).
    #[must_use]
    pub fn clamped(&self) -> Self {
        let mut out = self.clone();
        out.fps = out.fps.clamp(MIN_FPS, MAX_FPS);
        out.duration_ms = out.duration_ms.clamp(MIN_DURATION_MS, MAX_DURATION_MS);

        let mut merged: Vec<Track> = Vec::with_capacity(out.tracks.len());
        for mut track in out.tracks.drain(..) {
            track.normalize();
            if track.keyframes.is_empty() {
                continue;
            }
            if let Some(existing) = merged.iter_mut().find(|t| t.prop == track.prop) {
                for kf in track.keyframes {
                    existing.upsert(kf);
                }
            } else {
                merged.push(track);
            }
        }
        out.tracks = merged;
        out
    }

    /// Serializes this clip into compact JSON for `data-motion` storage.
    #[must_use]
    pub fn encode(&self) -> String {
        let clean = self.clamped();
        serde_json::to_string(&clean).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Deserializes a clip from compact `data-motion` JSON, clamping `fps` to
    /// `1..=240`, `duration_ms` to `50..=600_000`, and normalizing tracks.
    pub fn decode(raw: &str) -> Result<Self, MotionError> {
        let clip: Self =
            serde_json::from_str(raw).map_err(|e| MotionError::InvalidJson(e.to_string()))?;
        Ok(clip.clamped())
    }
}
