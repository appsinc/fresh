//! Portable non-destructive GPU photo grading, RGB histogram, film presets,
//! masks, crop/straighten, and `data-photo` serialization.
//!
//! Compiles to native and `wasm32-unknown-unknown` with zero `rune`, `tokio`,
//! filesystem, networking, or threading dependencies.

pub mod crop;
pub mod eval;
pub mod grade;
pub mod histogram;
pub mod mask;
pub mod presets;

use std::fmt;

pub use crate::crop::{AspectPreset, CropRect};
pub use crate::eval::{grade_image_rgba, grade_pixel_cpu, grade_pixel_packed, photo_grade_wgsl};
pub use crate::grade::{ATTR_NAME, IDENTITY_CURVE, PROP_KEY, PhotoGrade};
pub use crate::histogram::{BINS, Histogram};
pub use crate::mask::{AdjustMask, MaskKind};
pub use crate::presets::{PhotoPreset, all_presets, find_preset};

/// Errors produced when decoding or validating serialized photo grades.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhotoError {
    /// Serialized `data-photo` JSON could not be parsed.
    InvalidJson(String),
}

impl fmt::Display for PhotoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(msg) => write!(f, "invalid photo grade JSON: {msg}"),
        }
    }
}

impl std::error::Error for PhotoError {}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::eval::srgb_to_linear_ch;

    #[test]
    fn identity_grade_preserves_pixels_within_tolerance() {
        let grade = PhotoGrade::default();
        assert!(grade.is_identity());

        let samples: &[[f32; 4]] = &[
            [0.0, 0.0, 0.0, 1.0],
            [1.0, 1.0, 1.0, 1.0],
            [0.5, 0.5, 0.5, 1.0],
            [0.18, 0.42, 0.77, 0.65],
            [0.95, 0.05, 0.33, 1.0],
            [0.01, 0.02, 0.03, 0.25],
        ];
        for &px in samples {
            let out = grade_pixel_cpu(px, [0.37, 0.61], &grade);
            for c in 0..4 {
                assert!(
                    (out[c] - px[c]).abs() < 1e-4,
                    "channel {c} drifted: in={} out={}",
                    px[c],
                    out[c]
                );
            }
        }
    }

    #[test]
    fn exposure_plus_one_doubles_linear_light() {
        let grade = PhotoGrade {
            exposure: 1.0,
            ..PhotoGrade::default()
        };
        assert!(!grade.is_identity());

        let px = [0.35, 0.45, 0.55, 0.9];
        let out = grade_pixel_cpu(px, [0.5, 0.5], &grade);
        for c in 0..3 {
            let lin_in = srgb_to_linear_ch(px[c]);
            let lin_out = srgb_to_linear_ch(out[c]);
            assert!(
                (lin_out - 2.0 * lin_in).abs() < 1e-4,
                "channel {c}: expected {}, got {}",
                2.0 * lin_in,
                lin_out
            );
        }
        assert!((out[3] - px[3]).abs() < 1e-6);
    }

    #[test]
    fn noir_bw_produces_neutral_grayscale() {
        let noir = (find_preset("noir_bw").expect("noir_bw preset").grade)();
        assert_eq!(noir.saturation, -100.0);

        let colors: &[[f32; 4]] = &[
            [0.9, 0.2, 0.1, 1.0],
            [0.1, 0.8, 0.2, 1.0],
            [0.2, 0.3, 0.95, 0.8],
            [0.65, 0.45, 0.25, 1.0],
        ];
        for (i, &px) in colors.iter().enumerate() {
            let uv = [0.15 + i as f32 * 0.2, 0.25 + i as f32 * 0.15];
            let out = grade_pixel_cpu(px, uv, &noir);
            assert!(
                (out[0] - out[1]).abs() < 1e-5 && (out[1] - out[2]).abs() < 1e-5,
                "expected neutral grayscale for {px:?}, got {out:?}"
            );
            assert!((out[3] - px[3]).abs() < 1e-6);
        }
    }

    #[test]
    fn before_after_split_leaves_left_ungraded_and_right_graded() {
        let grade = PhotoGrade {
            exposure: 1.2,
            saturation: -100.0,
            before_after: Some(0.5),
            ..PhotoGrade::default()
        };
        let px = [0.8, 0.25, 0.15, 1.0];

        let left = grade_pixel_cpu(px, [0.25, 0.5], &grade);
        assert_eq!(left, px);

        let right = grade_pixel_cpu(px, [0.75, 0.5], &grade);
        assert_ne!(right, px);
        assert!((right[0] - right[1]).abs() < 1e-5);
        assert!((right[1] - right[2]).abs() < 1e-5);

        // Also verify full-buffer grading across a 4x1 strip.
        let src = [200u8, 60, 40, 255].repeat(4);
        let graded = grade_image_rgba(&src, 4, 1, &grade);
        // Pixels 0 and 1 have centers 0.125 and 0.375 (< 0.5): ungraded.
        assert_eq!(&graded[0..4], &[200, 60, 40, 255]);
        assert_eq!(&graded[4..8], &[200, 60, 40, 255]);
        // Pixels 2 and 3 have centers 0.625 and 0.875 (>= 0.5): grayscale & brighter.
        assert_eq!(graded[8], graded[9]);
        assert_eq!(graded[9], graded[10]);
        assert_ne!(&graded[8..12], &[200, 60, 40, 255]);
    }

    #[test]
    fn histogram_computes_exact_clips_and_ignores_transparent() {
        let black = [0u8, 0, 0, 255].repeat(10);
        let h_black = Histogram::from_rgba(&black);
        assert_eq!(h_black.pixel_count, 10);
        assert!((h_black.shadow_clip_pct - 100.0).abs() < 1e-5);
        assert!(h_black.highlight_clip_pct.abs() < 1e-5);
        assert!((h_black.luma[0] - 1.0).abs() < 1e-5);

        let white = [255u8, 255, 255, 255].repeat(8);
        let h_white = Histogram::from_rgba(&white);
        assert_eq!(h_white.pixel_count, 8);
        assert!(h_white.shadow_clip_pct.abs() < 1e-5);
        assert!((h_white.highlight_clip_pct - 100.0).abs() < 1e-5);
        assert!((h_white.luma[BINS - 1] - 1.0).abs() < 1e-5);

        // 2 black, 2 white, 4 mid-gray, 4 fully transparent (ignored) => 25% shadow, 25% highlight.
        let mut mixed = Vec::new();
        mixed.extend_from_slice(&[0, 0, 0, 255].repeat(2));
        mixed.extend_from_slice(&[255, 255, 255, 255].repeat(2));
        mixed.extend_from_slice(&[128, 128, 128, 255].repeat(4));
        mixed.extend_from_slice(&[0, 0, 0, 0].repeat(4));
        let h_mixed = Histogram::from_rgba(&mixed);
        assert_eq!(h_mixed.pixel_count, 8);
        assert!((h_mixed.shadow_clip_pct - 25.0).abs() < 1e-4);
        assert!((h_mixed.highlight_clip_pct - 25.0).abs() < 1e-4);

        let transparent_only = [0u8, 0, 0, 0].repeat(5);
        let h_empty = Histogram::from_rgba(&transparent_only);
        assert_eq!(h_empty.pixel_count, 0);
        assert_eq!(h_empty.shadow_clip_pct, 0.0);
        assert_eq!(h_empty.highlight_clip_pct, 0.0);
    }

    #[test]
    fn mask_radial_and_linear_falloff_work() {
        let mut radial = AdjustMask::radial("r1", "Center glow", [0.5, 0.5], [0.4, 0.4]);
        radial.feather = 0.5;
        radial.exposure = 1.5;

        assert!((radial.weight_at(0.5, 0.5) - 1.0).abs() < 1e-5);
        let mid = radial.weight_at(0.8, 0.5);
        assert!(
            mid > 0.0 && mid < 1.0,
            "expected feathered falloff, got {mid}"
        );
        assert!(radial.weight_at(0.95, 0.5).abs() < 1e-5);

        let mut radial_inv = radial.clone();
        radial_inv.invert = true;
        assert!(radial_inv.weight_at(0.5, 0.5).abs() < 1e-5);
        assert!((radial_inv.weight_at(0.95, 0.5) - 1.0).abs() < 1e-5);

        let mut linear = AdjustMask::linear("l1", "Sky darken", [0.0, 0.0], [0.0, 1.0]);
        linear.feather = 1.0;
        linear.exposure = -1.0;
        assert!((linear.weight_at(0.5, 0.0) - 1.0).abs() < 1e-5);
        assert!((linear.weight_at(0.5, 0.5) - 0.5).abs() < 1e-5);
        assert!(linear.weight_at(0.5, 1.0).abs() < 1e-5);

        // Verify the active mask actually alters pixel brightness at the center vs outside.
        let grade = PhotoGrade {
            masks: vec![radial],
            ..PhotoGrade::default()
        };
        let px = [0.3, 0.3, 0.3, 1.0];
        let center = grade_pixel_cpu(px, [0.5, 0.5], &grade);
        let edge = grade_pixel_cpu(px, [0.98, 0.98], &grade);
        assert!(center[0] > edge[0] + 0.15);
        assert!((edge[0] - px[0]).abs() < 1e-4);
    }

    #[test]
    fn crop_fit_aspect_and_clamping() {
        assert!(CropRect::full().is_full());

        let sq = CropRect::fit_aspect(AspectPreset::Square1x1, 1600.0, 900.0);
        assert!(!sq.is_full());
        assert!((sq.h - 1.0).abs() < 1e-5);
        assert!((sq.w * 1600.0 - sq.h * 900.0).abs() < 1e-2);
        assert!((sq.x - (1.0 - sq.w) * 0.5).abs() < 1e-5);

        let wide = CropRect::fit_aspect(AspectPreset::Wide16x9, 1000.0, 1000.0);
        assert!((wide.w - 1.0).abs() < 1e-5);
        assert!(((wide.w * 1000.0) / (wide.h * 1000.0) - 16.0 / 9.0).abs() < 1e-3);

        let dirty = CropRect {
            x: -5.0,
            y: f32::NAN,
            w: 0.0,
            h: 5.0,
            angle_deg: 999.0,
            aspect: AspectPreset::Free,
        };
        let clean = dirty.clamped();
        assert!(clean.x >= 0.0 && clean.x + clean.w <= 1.0 + 1e-5);
        assert!(clean.y >= 0.0 && clean.y + clean.h <= 1.0 + 1e-5);
        assert!((clean.angle_deg - 180.0).abs() < 1e-5);
    }

    #[test]
    fn all_eight_presets_exist_and_round_trip_codec() {
        let presets = all_presets();
        assert_eq!(presets.len(), 8);

        let expected_ids = [
            "neutral",
            "portra_400",
            "kodachrome",
            "cinestill_800t",
            "fuji_velvia",
            "noir_bw",
            "matte_editorial",
            "teal_orange",
        ];
        for id in expected_ids {
            let preset = find_preset(id).unwrap_or_else(|| panic!("missing preset {id}"));
            let grade = (preset.grade)();
            assert_eq!(grade.preset.as_deref(), Some(id));
            if id == "neutral" {
                assert!(grade.is_identity());
            } else {
                assert!(!grade.is_identity(), "preset {id} should modify the image");
            }
            let encoded = grade.encode();
            let decoded = PhotoGrade::decode(&encoded).expect("decode preset");
            assert_eq!(decoded, grade.clamped(), "round-trip mismatch for {id}");
        }
        assert!(find_preset("does_not_exist").is_none());
    }

    #[test]
    fn decode_clamps_out_of_range_and_rejects_malformed() {
        let raw = r#"{"exposure": 99.0, "contrast": -500.0, "grain": -20.0, "before_after": 3.5}"#;
        let g = PhotoGrade::decode(raw).expect("valid json");
        assert_eq!(g.exposure, 5.0);
        assert_eq!(g.contrast, -100.0);
        assert_eq!(g.grain, 0.0);
        assert_eq!(g.before_after, Some(1.0));

        assert!(PhotoGrade::decode("").is_err());
        assert!(PhotoGrade::decode("{not json").is_err());
    }

    #[test]
    fn pack_uniforms_layout_matches_contract() {
        let mut mask = AdjustMask::linear("m", "Grad", [0.1, 0.2], [0.8, 0.9]);
        mask.invert = true;
        mask.feather = 0.75;
        mask.exposure = 0.5;
        mask.contrast = 20.0;
        mask.saturation = -30.0;
        mask.temperature = 40.0;

        let grade = PhotoGrade {
            exposure: 1.5,
            contrast: 50.0,
            highlights: -25.0,
            shadows: 40.0,
            whites: 10.0,
            blacks: -15.0,
            temperature: 30.0,
            tint: -20.0,
            vibrance: 25.0,
            saturation: -50.0,
            hue: 90.0,
            curve: [0.05, 0.22, 0.5, 0.78, 0.95],
            shadow_hue: 180.0,
            shadow_sat: 40.0,
            highlight_hue: 0.0,
            highlight_sat: 60.0,
            split_balance: 20.0,
            clarity: 15.0,
            sharpen: 35.0,
            vignette: -45.0,
            grain: 20.0,
            fade: 10.0,
            before_after: Some(0.4),
            crop: Some(CropRect {
                x: 0.1,
                y: 0.2,
                w: 0.6,
                h: 0.5,
                angle_deg: 0.0,
                aspect: AspectPreset::Free,
            }),
            masks: vec![mask],
            preset: None,
        };

        let u = grade.pack_uniforms();
        assert_eq!(u[0], [1.5, 0.5, -0.25, 0.4]);
        assert_eq!(u[1], [0.1, -0.15, 0.3, -0.2]);
        assert!((u[2][0] - 0.25).abs() < 1e-6);
        assert!((u[2][1] - (-0.5)).abs() < 1e-6);
        assert!((u[2][2] - 90.0_f32.to_radians()).abs() < 1e-6);
        assert!((u[2][3] - 0.1).abs() < 1e-6);
        assert_eq!(u[3], [-0.45, 0.2, 0.15, 0.35]);
        assert_eq!(u[4], [0.05, 0.22, 0.5, 0.78]);
        assert_eq!(u[5], [0.95, 0.2, 0.4, 1.0]);
        assert_eq!(u[6], [0.0, 1.0, 1.0, 0.4]); // hue 180 = cyan
        assert_eq!(u[7], [1.0, 0.0, 0.0, 0.6]); // hue 0 = red
        assert_eq!(u[8], [1.0, 1.0, 0.75, 1.0]);
        assert_eq!(u[9], [0.1, 0.2, 0.8, 0.9]);
        assert_eq!(u[10], [0.5, 0.2, -0.3, 0.4]);
        assert_eq!(u[11], [0.1, 0.2, 0.6, 0.5]);
    }

    #[test]
    fn photo_grade_wgsl_has_valid_balanced_syntax_and_signature() {
        let src = photo_grade_wgsl();
        assert!(
            src.contains(
                "fn apply_photo_grade(rgba: vec4<f32>, uv: vec2<f32>, g: array<vec4<f32>, 12>) -> vec4<f32>"
            ),
            "missing required apply_photo_grade signature"
        );
        // Must never use GLSL mod().
        assert!(!src.contains("mod("), "WGSL must not use GLSL mod()");
        // Must have balanced braces, parens, and brackets.
        let mut braces = 0i32;
        let mut parens = 0i32;
        let mut brackets = 0i32;
        for ch in src.chars() {
            match ch {
                '{' => braces += 1,
                '}' => braces -= 1,
                '(' => parens += 1,
                ')' => parens -= 1,
                '[' => brackets += 1,
                ']' => brackets -= 1,
                _ => {}
            }
            assert!(braces >= 0 && parens >= 0 && brackets >= 0);
        }
        assert_eq!((braces, parens, brackets), (0, 0, 0));
    }

    proptest! {
        #[test]
        fn prop_grade_encode_decode_roundtrip_and_finite_pixels(
            exposure in -6.0f32..6.0,
            contrast in -120.0f32..120.0,
            highlights in -120.0f32..120.0,
            shadows in -120.0f32..120.0,
            temperature in -120.0f32..120.0,
            saturation in -120.0f32..120.0,
            hue in -200.0f32..200.0,
            vignette in -120.0f32..120.0,
            grain in -10.0f32..120.0,
            fade in -10.0f32..120.0,
            r in 0.0f32..=1.0,
            g in 0.0f32..=1.0,
            b in 0.0f32..=1.0,
            a in 0.0f32..=1.0,
            u in 0.0f32..=1.0,
            v in 0.0f32..=1.0,
        ) {
            let grade = PhotoGrade {
                exposure,
                contrast,
                highlights,
                shadows,
                temperature,
                saturation,
                hue,
                vignette,
                grain,
                fade,
                ..PhotoGrade::default()
            };
            let encoded = grade.encode();
            let decoded = PhotoGrade::decode(&encoded).expect("decode generated grade");
            prop_assert_eq!(decoded.clone(), grade.clamped());

            let out = grade_pixel_cpu([r, g, b, a], [u, v], &decoded);
            for ch in out {
                prop_assert!(ch.is_finite());
                prop_assert!((0.0..=1.0).contains(&ch));
            }
            prop_assert!((out[3] - a).abs() < 1e-6);
        }
    }
}
