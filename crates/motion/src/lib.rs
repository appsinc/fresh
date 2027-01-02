//! Portable keyframe timeline clips, Cubic Bezier and Spring physics
//! interpolation, `data-motion` codec, and CSS / React Motion / SwiftUI export.
//!
//! Compiles to native and `wasm32-unknown-unknown` with zero `rune`, `tokio`,
//! filesystem, networking, or threading dependencies.

#![forbid(unsafe_code)]

pub mod clip;
pub mod easing;
pub mod eval;
pub mod export;
pub mod presets;

use std::fmt;

pub use crate::clip::{
    ATTR_NAME, Keyframe, MAX_DURATION_MS, MAX_FPS, MIN_DURATION_MS, MIN_FPS, MotionClip, PROP_KEY,
    Track, TrackProp,
};
pub use crate::easing::Easing;
pub use crate::eval::{FramePose, evaluate, sample_track};
pub use crate::export::{MotionExportTarget, export_animation};
pub use crate::presets::{MotionPreset, all_presets, find_preset};

/// Errors produced when decoding or validating serialized motion clips.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MotionError {
    /// Serialized `data-motion` JSON could not be parsed.
    InvalidJson(String),
}

impl fmt::Display for MotionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(msg) => write!(f, "invalid motion clip JSON: {msg}"),
        }
    }
}

impl std::error::Error for MotionError {}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use proptest::prelude::*;

    use super::*;

    #[test]
    fn constants_and_track_prop_metadata() {
        assert_eq!(PROP_KEY, "prop:motion");
        assert_eq!(ATTR_NAME, "data-motion");
        assert_eq!(TrackProp::all().len(), 11);

        for &prop in TrackProp::all() {
            assert!(!prop.label().is_empty());
            assert!(prop.default_value().is_finite());
        }
        assert_eq!(TrackProp::Scale.default_value(), 1.0);
        assert_eq!(TrackProp::Opacity.default_value(), 1.0);
        assert_eq!(TrackProp::Rotation.unit(), "deg");
        assert_eq!(TrackProp::X.unit(), "px");
    }

    #[test]
    fn cubic_bezier_boundaries_and_monotonicity() {
        let curves = [
            Easing::Linear,
            Easing::EaseIn,
            Easing::EaseOut,
            Easing::EaseInOut,
            Easing::apple_ease(),
            Easing::CubicBezier(0.16, 1.0, 0.3, 1.0),
            Easing::CubicBezier(0.7, 0.0, 0.84, 0.0),
        ];

        for curve in curves {
            assert_eq!(curve.sample(0.0, 1.0), 0.0);
            assert_eq!(curve.sample(-0.5, 1.0), 0.0);
            assert_eq!(curve.sample(1.0, 1.0), 1.0);
            assert_eq!(curve.sample(1.5, 1.0), 1.0);
            assert_eq!(curve.sample(f32::NAN, 1.0), 0.0);

            let mut prev = 0.0_f32;
            for step in 1..=100 {
                let t = step as f32 / 100.0;
                let y = curve.sample(t, 1.0);
                assert!(y.is_finite(), "non-finite bezier value at t={t}");
                assert!(
                    y >= prev - 1e-5,
                    "curve {curve:?} decreased from {prev} to {y} at t={t}"
                );
                prev = y;
            }
        }

        // EaseIn is slower at midpoint than Linear; EaseOut is faster at midpoint.
        assert!(Easing::EaseIn.sample(0.5, 1.0) < 0.4);
        assert!(Easing::EaseOut.sample(0.5, 1.0) > 0.6);
        assert!((Easing::EaseInOut.sample(0.5, 1.0) - 0.5).abs() < 1e-4);

        // StepEnd holds 0 until progress >= 1.
        assert_eq!(Easing::StepEnd.sample(0.0, 1.0), 0.0);
        assert_eq!(Easing::StepEnd.sample(0.999, 1.0), 0.0);
        assert_eq!(Easing::StepEnd.sample(1.0, 1.0), 1.0);
    }

    #[test]
    fn spring_regimes_overshoot_and_converge_to_one() {
        // Underdamped bouncy spring overshoots > 1.0 and converges near 1.0.
        let bouncy = Easing::bouncy_spring();
        assert_eq!(bouncy.sample(0.0, 1.0), 0.0);
        assert_eq!(bouncy.sample(1.0, 1.0), 1.0);

        let mut peak = 0.0_f32;
        for step in 1..200 {
            let p = step as f32 / 200.0;
            let v = bouncy.sample(p, 1.0);
            assert!(v.is_finite());
            if v > peak {
                peak = v;
            }
        }
        assert!(
            peak > 1.10,
            "expected bouncy spring overshoot > 1.10, got {peak}"
        );
        let settled = bouncy.sample(0.98, 1.5);
        assert!(
            (settled - 1.0).abs() < 0.01,
            "bouncy spring failed to settle: {settled}"
        );

        // Critically damped spring (zeta == 1.0: c = 2 * sqrt(k * m)) is monotonic without overshoot.
        let critical = Easing::Spring {
            stiffness: 100.0,
            damping: 20.0,
            mass: 1.0,
        };
        let mut prev = 0.0_f32;
        for step in 1..=100 {
            let p = step as f32 / 100.0;
            let v = critical.sample(p, 1.5);
            assert!(
                v >= prev - 1e-5,
                "critical spring oscillated: {prev} -> {v}"
            );
            assert!(v <= 1.0 + 1e-5, "critical spring overshot: {v}");
            prev = v;
        }
        assert!((critical.sample(0.99, 1.5) - 1.0).abs() < 1e-3);

        // Overdamped spring (zeta > 1.0) is monotonic without overshoot and settles smoothly.
        let overdamped = Easing::Spring {
            stiffness: 100.0,
            damping: 40.0,
            mass: 1.0,
        };
        let mut prev_od = 0.0_f32;
        for step in 1..=100 {
            let p = step as f32 / 100.0;
            let v = overdamped.sample(p, 3.0);
            assert!(
                v >= prev_od - 1e-5,
                "overdamped spring oscillated: {prev_od} -> {v}"
            );
            assert!(v <= 1.0 + 1e-5, "overdamped spring overshot: {v}");
            prev_od = v;
        }
        assert!((overdamped.sample(0.99, 3.0) - 1.0).abs() < 0.01);
    }

    #[test]
    fn easing_presets_labels_and_css_timing() {
        let presets = Easing::all_presets();
        assert!(presets.len() >= 9);
        for &(name, easing) in presets {
            assert!(!name.is_empty());
            assert!(!easing.label().is_empty());
            let css = easing.css_timing();
            assert!(!css.is_empty());
        }
        assert_eq!(Easing::Linear.css_timing(), "linear");
        assert_eq!(Easing::EaseOut.css_timing(), "ease-out");
        assert_eq!(Easing::StepEnd.css_timing(), "steps(1, end)");
        assert!(
            Easing::apple_ease()
                .css_timing()
                .starts_with("cubic-bezier(")
        );
        assert!(Easing::snappy_spring().css_timing().starts_with("linear("));
    }

    #[test]
    fn clip_helpers_upsert_remove_clear_and_clamping() {
        let mut clip = MotionClip::default();
        assert_eq!(clip.name, "Entrance");
        assert_eq!(clip.duration_ms, 1200);
        assert_eq!(clip.fps, 60);
        assert!(clip.looping);
        assert!(clip.autoplay);
        assert!(clip.is_empty());

        clip.upsert_keyframe(TrackProp::X, Keyframe::new(500, 100.0, Easing::Linear));
        clip.upsert_keyframe(TrackProp::X, Keyframe::new(0, 0.0, Easing::EaseOut));
        clip.upsert_keyframe(TrackProp::X, Keyframe::new(500, 200.0, Easing::Linear));
        clip.upsert_keyframe(TrackProp::Opacity, Keyframe::new(250, 0.5, Easing::Linear));

        assert!(!clip.is_empty());
        assert_eq!(clip.keyframe_times(), vec![0, 250, 500]);
        assert_eq!(clip.tracks[0].keyframes.len(), 2);
        assert_eq!(clip.tracks[0].keyframes[0].time_ms, 0);
        assert_eq!(clip.tracks[0].keyframes[1].value, 200.0);

        assert!(clip.remove_keyframe(TrackProp::Opacity, 250));
        assert!(!clip.remove_keyframe(TrackProp::Opacity, 250));
        assert_eq!(clip.tracks.len(), 1);

        clip.clear_track(TrackProp::X);
        assert!(clip.is_empty());
        assert!(clip.keyframe_times().is_empty());

        // Decode clamping and invalid JSON rejection.
        let raw = r#"{"name":"Bad","duration_ms":5,"fps":999,"looping":false,"autoplay":false,"tracks":[]}"#;
        let decoded = MotionClip::decode(raw).expect("valid json");
        assert_eq!(decoded.duration_ms, MIN_DURATION_MS);
        assert_eq!(decoded.fps, MAX_FPS);

        let raw_hi = r#"{"name":"Long","duration_ms":9999999,"fps":0,"looping":true,"autoplay":true,"tracks":[]}"#;
        let decoded_hi = MotionClip::decode(raw_hi).expect("valid json");
        assert_eq!(decoded_hi.duration_ms, MAX_DURATION_MS);
        assert_eq!(decoded_hi.fps, MIN_FPS);

        assert!(MotionClip::decode("").is_err());
        assert!(MotionClip::decode("{invalid").is_err());
    }

    #[test]
    fn evaluate_looping_vs_non_looping_and_clamping() {
        let mut clip = MotionClip {
            name: "Slide".to_owned(),
            duration_ms: 1000,
            fps: 60,
            looping: false,
            autoplay: true,
            tracks: vec![Track::new(
                TrackProp::X,
                vec![
                    Keyframe::new(200, 10.0, Easing::Linear),
                    Keyframe::new(800, 70.0, Easing::Linear),
                ],
            )],
        };

        // Before first keyframe clamps to first value.
        assert_eq!(evaluate(&clip, 0.0).dx, 10.0);
        assert_eq!(evaluate(&clip, 100.0).dx, 10.0);
        // Midpoint of [200, 800] is 500 -> 40.0.
        assert!((evaluate(&clip, 500.0).dx - 40.0).abs() < 1e-4);
        // After last keyframe clamps to last value.
        assert_eq!(evaluate(&clip, 900.0).dx, 70.0);
        assert_eq!(evaluate(&clip, 5000.0).dx, 70.0);
        // Identity defaults on untouched props.
        let pose = evaluate(&clip, 500.0);
        assert_eq!(pose.scale, 1.0);
        assert_eq!(pose.opacity, None);

        // Looping wraps modulo duration_ms.
        clip.looping = true;
        assert!((evaluate(&clip, 1500.0).dx - 40.0).abs() < 1e-4);
        assert!((evaluate(&clip, 2500.0).dx - 40.0).abs() < 1e-4);
        assert!((evaluate(&clip, 1000.0).dx - 10.0).abs() < 1e-4);
    }

    #[test]
    fn all_six_presets_round_trip_and_export_cleanly() {
        let presets = all_presets();
        assert_eq!(presets.len(), 6);

        let expected_ids = [
            "fade_up",
            "spring_pop",
            "float_loop",
            "pulse_glow",
            "slide_reveal",
            "card_tilt",
        ];
        let mut seen = HashSet::new();
        for id in expected_ids {
            assert!(seen.insert(id));
            let preset = find_preset(id).unwrap_or_else(|| panic!("missing preset {id}"));
            assert!(!preset.name.is_empty());
            assert!(!preset.category.is_empty());
            assert!(!preset.description.is_empty());

            let clip = (preset.build)();
            assert!(!clip.is_empty());

            let encoded = clip.encode();
            let decoded = MotionClip::decode(&encoded).expect("preset must round-trip");
            assert_eq!(decoded, clip, "round-trip mismatch for {id}");

            // Mid-clip evaluation must be finite.
            let mid = evaluate(&clip, clip.duration_ms as f32 * 0.5);
            assert!(mid.dx.is_finite());
            assert!(mid.dy.is_finite());
            assert!(mid.scale.is_finite());
            assert!(mid.rotation_deg.is_finite());

            // All 3 export targets must emit non-empty valid snippets.
            let css = export_animation(&clip, "Hero Card", MotionExportTarget::CssKeyframes);
            assert!(css.contains("@keyframes hero-card"));
            assert!(css.contains(".animate-hero-card"));
            assert!(css.contains("animation:"));

            let framer = export_animation(&clip, "Hero Card", MotionExportTarget::FramerMotion);
            assert!(framer.contains("<motion.div"));
            assert!(framer.contains("initial={{"));
            assert!(framer.contains("animate={{"));
            assert!(framer.contains("transition={{"));

            let swift = export_animation(&clip, "Hero Card", MotionExportTarget::SwiftUI);
            assert!(swift.contains("HeroCard()"));
            assert!(swift.contains(".animation("));
            assert!(swift.contains("value: isAnimating"));
        }

        assert!(find_preset("nonexistent").is_none());

        // Specific export assertions for spring vs cubic-bezier presets.
        let fade_up = (find_preset("fade_up").unwrap().build)();
        let framer_spring = export_animation(&fade_up, "Card", MotionExportTarget::FramerMotion);
        assert!(framer_spring.contains("type: \"spring\""));
        assert!(framer_spring.contains("stiffness: 380"));

        let swift_spring = export_animation(&fade_up, "Card", MotionExportTarget::SwiftUI);
        assert!(swift_spring.contains(".spring(response:"));
        assert!(swift_spring.contains("dampingFraction:"));
        assert!(swift_spring.contains(".offset("));
        assert!(swift_spring.contains(".opacity("));

        let slide_reveal = (find_preset("slide_reveal").unwrap().build)();
        let css_slide = export_animation(&slide_reveal, "Banner", MotionExportTarget::CssKeyframes);
        assert!(css_slide.contains("filter: blur("));
        assert!(css_slide.contains("ease-out"));
    }

    fn arb_easing() -> impl Strategy<Value = Easing> {
        prop_oneof![
            Just(Easing::Linear),
            Just(Easing::EaseIn),
            Just(Easing::EaseOut),
            Just(Easing::EaseInOut),
            Just(Easing::StepEnd),
            (0.0f32..=1.0, -1.0f32..=2.0, 0.0f32..=1.0, -1.0f32..=2.0)
                .prop_map(|(x1, y1, x2, y2)| Easing::CubicBezier(x1, y1, x2, y2)),
            (10.0f32..=1000.0, 1.0f32..=100.0, 0.1f32..=10.0).prop_map(|(s, d, m)| {
                Easing::Spring {
                    stiffness: s,
                    damping: d,
                    mass: m,
                }
            }),
        ]
    }

    fn arb_track_prop() -> impl Strategy<Value = TrackProp> {
        (0..TrackProp::all().len()).prop_map(|i| TrackProp::all()[i])
    }

    fn arb_clean_f32() -> impl Strategy<Value = f32> {
        (-2000_i32..=2000_i32).prop_map(|n| n as f32 * 0.25)
    }

    proptest! {
        #[test]
        fn prop_easing_always_finite_and_exact_at_boundaries(
            easing in arb_easing(),
            progress in -0.5_f32..1.5_f32,
            duration_s in 0.01_f32..10.0_f32,
        ) {
            let v = easing.sample(progress, duration_s);
            prop_assert!(v.is_finite());
            prop_assert_eq!(easing.sample(0.0, duration_s), 0.0);
            prop_assert_eq!(easing.sample(1.0, duration_s), 1.0);
        }

        #[test]
        fn prop_clip_codec_round_trip_and_finite_evaluation(
            name in "[A-Za-z0-9 ]{1,16}",
            duration_ms in MIN_DURATION_MS..=60_000u32,
            fps in MIN_FPS..=MAX_FPS,
            looping in any::<bool>(),
            autoplay in any::<bool>(),
            ops in prop::collection::vec(
                (arb_track_prop(), 0u32..=60_000u32, arb_clean_f32(), arb_easing()),
                0..16,
            ),
            eval_time in -1000.0_f32..120_000.0_f32,
        ) {
            let mut clip = MotionClip {
                name,
                duration_ms,
                fps,
                looping,
                autoplay,
                tracks: Vec::new(),
            };
            for (prop, t, val, easing) in ops {
                clip.upsert_keyframe(prop, Keyframe::new(t, val, easing));
            }

            let encoded = clip.encode();
            let decoded = MotionClip::decode(&encoded).expect("encoded clip must decode");
            prop_assert_eq!(decoded.clone(), clip.clamped());

            let pose = evaluate(&decoded, eval_time);
            prop_assert!(pose.dx.is_finite());
            prop_assert!(pose.dy.is_finite());
            prop_assert!(pose.rotation_deg.is_finite());
            prop_assert!(pose.scale.is_finite());
            if let Some(op) = pose.opacity {
                prop_assert!(op.is_finite() && (0.0..=1.0).contains(&op));
            }
            if let Some(w) = pose.width {
                prop_assert!(w.is_finite() && w >= 0.0);
            }
            if let Some(h) = pose.height {
                prop_assert!(h.is_finite() && h >= 0.0);
            }
            if let Some(r) = pose.radius {
                prop_assert!(r.is_finite() && r >= 0.0);
            }
            if let Some(b) = pose.blur {
                prop_assert!(b.is_finite() && b >= 0.0);
            }
        }

        #[test]
        fn prop_decode_never_panics(raw in ".*") {
            let _ = MotionClip::decode(&raw);
        }
    }
}
