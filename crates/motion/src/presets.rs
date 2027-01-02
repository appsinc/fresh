//! Curated ready-to-use motion clip presets.

use crate::clip::{Keyframe, MotionClip, Track, TrackProp};
use crate::easing::Easing;

/// Metadata and builder for a built-in motion preset.
#[derive(Debug, Clone, Copy)]
pub struct MotionPreset {
    /// Stable preset identifier.
    pub id: &'static str,
    /// Display name shown in the Motion preset gallery.
    pub name: &'static str,
    /// Grouping category (`Entrance`, `Ambient`, `Interactive`).
    pub category: &'static str,
    /// Short description of the motion curve and visual effect.
    pub description: &'static str,
    /// Constructor returning a fresh [`MotionClip`].
    pub build: fn() -> MotionClip,
}

fn build_fade_up() -> MotionClip {
    let easing = Easing::snappy_spring();
    MotionClip {
        name: "Fade Up".to_owned(),
        duration_ms: 600,
        fps: 60,
        looping: false,
        autoplay: true,
        tracks: vec![
            Track::new(
                TrackProp::Y,
                vec![
                    Keyframe::new(0, 24.0, easing),
                    Keyframe::new(600, 0.0, easing),
                ],
            ),
            Track::new(
                TrackProp::Opacity,
                vec![
                    Keyframe::new(0, 0.0, easing),
                    Keyframe::new(600, 1.0, easing),
                ],
            ),
        ],
    }
}

fn build_spring_pop() -> MotionClip {
    let easing = Easing::bouncy_spring();
    MotionClip {
        name: "Spring Pop".to_owned(),
        duration_ms: 700,
        fps: 60,
        looping: false,
        autoplay: true,
        tracks: vec![
            Track::new(
                TrackProp::Scale,
                vec![
                    Keyframe::new(0, 0.82, easing),
                    Keyframe::new(700, 1.0, easing),
                ],
            ),
            Track::new(
                TrackProp::Opacity,
                vec![
                    Keyframe::new(0, 0.0, easing),
                    Keyframe::new(700, 1.0, easing),
                ],
            ),
        ],
    }
}

fn build_float_loop() -> MotionClip {
    let easing = Easing::EaseInOut;
    MotionClip {
        name: "Float Loop".to_owned(),
        duration_ms: 2400,
        fps: 60,
        looping: true,
        autoplay: true,
        tracks: vec![
            Track::new(
                TrackProp::Y,
                vec![
                    Keyframe::new(0, 0.0, easing),
                    Keyframe::new(1200, -10.0, easing),
                    Keyframe::new(2400, 0.0, easing),
                ],
            ),
            Track::new(
                TrackProp::Rotation,
                vec![
                    Keyframe::new(0, -1.5, easing),
                    Keyframe::new(1200, 1.5, easing),
                    Keyframe::new(2400, -1.5, easing),
                ],
            ),
        ],
    }
}

fn build_pulse_glow() -> MotionClip {
    let easing = Easing::EaseInOut;
    MotionClip {
        name: "Pulse Glow".to_owned(),
        duration_ms: 1800,
        fps: 60,
        looping: true,
        autoplay: true,
        tracks: vec![
            Track::new(
                TrackProp::Scale,
                vec![
                    Keyframe::new(0, 1.0, easing),
                    Keyframe::new(900, 1.04, easing),
                    Keyframe::new(1800, 1.0, easing),
                ],
            ),
            Track::new(
                TrackProp::Opacity,
                vec![
                    Keyframe::new(0, 0.85, easing),
                    Keyframe::new(900, 1.0, easing),
                    Keyframe::new(1800, 0.85, easing),
                ],
            ),
        ],
    }
}

fn build_slide_reveal() -> MotionClip {
    let easing = Easing::EaseOut;
    MotionClip {
        name: "Slide Reveal".to_owned(),
        duration_ms: 650,
        fps: 60,
        looping: false,
        autoplay: true,
        tracks: vec![
            Track::new(
                TrackProp::X,
                vec![
                    Keyframe::new(0, -40.0, easing),
                    Keyframe::new(650, 0.0, easing),
                ],
            ),
            Track::new(
                TrackProp::Opacity,
                vec![
                    Keyframe::new(0, 0.0, easing),
                    Keyframe::new(650, 1.0, easing),
                ],
            ),
            Track::new(
                TrackProp::Blur,
                vec![
                    Keyframe::new(0, 8.0, easing),
                    Keyframe::new(650, 0.0, easing),
                ],
            ),
        ],
    }
}

fn build_card_tilt() -> MotionClip {
    let easing = Easing::gentle_spring();
    MotionClip {
        name: "Card Tilt".to_owned(),
        duration_ms: 1600,
        fps: 60,
        looping: true,
        autoplay: true,
        tracks: vec![
            Track::new(
                TrackProp::Rotation,
                vec![
                    Keyframe::new(0, 0.0, easing),
                    Keyframe::new(533, 4.0, easing),
                    Keyframe::new(1067, -3.0, easing),
                    Keyframe::new(1600, 0.0, easing),
                ],
            ),
            Track::new(
                TrackProp::Scale,
                vec![
                    Keyframe::new(0, 1.0, easing),
                    Keyframe::new(800, 1.03, easing),
                    Keyframe::new(1600, 1.0, easing),
                ],
            ),
        ],
    }
}

const PRESETS: &[MotionPreset] = &[
    MotionPreset {
        id: "fade_up",
        name: "Fade Up",
        category: "Entrance",
        description: "Snappy spring upward entrance with opacity fade-in.",
        build: build_fade_up,
    },
    MotionPreset {
        id: "spring_pop",
        name: "Spring Pop",
        category: "Entrance",
        description: "Bouncy spring scale pop from 0.82x with opacity fade-in.",
        build: build_spring_pop,
    },
    MotionPreset {
        id: "float_loop",
        name: "Float Loop",
        category: "Ambient",
        description: "Gentle continuous vertical bob with subtle rotational sway.",
        build: build_float_loop,
    },
    MotionPreset {
        id: "pulse_glow",
        name: "Pulse Glow",
        category: "Ambient",
        description: "Soft breathing scale and opacity loop for highlight badges.",
        build: build_pulse_glow,
    },
    MotionPreset {
        id: "slide_reveal",
        name: "Slide Reveal",
        category: "Entrance",
        description: "Horizontal slide-in paired with de-blur and opacity reveal.",
        build: build_slide_reveal,
    },
    MotionPreset {
        id: "card_tilt",
        name: "Card Tilt",
        category: "Interactive",
        description: "Playful gentle-spring tilt and lift for interactive cards.",
        build: build_card_tilt,
    },
];

/// Returns all 6 built-in curated motion presets.
#[must_use]
pub const fn all_presets() -> &'static [MotionPreset] {
    PRESETS
}

/// Finds a built-in motion preset by its stable `id`.
#[must_use]
pub fn find_preset(id: &str) -> Option<&'static MotionPreset> {
    PRESETS.iter().find(|p| p.id == id)
}
