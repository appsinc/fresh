//! Non-destructive [`PhotoGrade`] state, validation, JSON codec, and GPU uniform packer.

use serde::{Deserialize, Serialize};

use crate::PhotoError;
use crate::crop::CropRect;
use crate::mask::{AdjustMask, MaskKind};

/// Document CRDT property key storing the serialized photo grade.
pub const PROP_KEY: &str = "prop:photo";

/// JSX attribute name carrying the serialized photo grade on an image element.
pub const ATTR_NAME: &str = "data-photo";

/// Identity 5-point tone curve control points at `x = 0.0, 0.25, 0.5, 0.75, 1.0`.
pub const IDENTITY_CURVE: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

/// Complete non-destructive photo grading state for an image layer.
///
/// All numeric fields default to neutral (`0.0` or the identity tone curve) so
/// `PhotoGrade::default()` produces zero visual change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhotoGrade {
    // Light
    /// Exposure offset in photographic stops / EV (`-5.0..=5.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub exposure: f32,
    /// Global contrast (`-100.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub contrast: f32,
    /// Highlight recovery / boost (`-100.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub highlights: f32,
    /// Shadow lift / deepen (`-100.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub shadows: f32,
    /// White point adjustment (`-100.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub whites: f32,
    /// Black point adjustment (`-100.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub blacks: f32,

    // Color
    /// White balance color temperature (`-100.0` cool .. `100.0` warm).
    #[serde(skip_serializing_if = "is_zero")]
    pub temperature: f32,
    /// White balance green-magenta tint (`-100.0` green .. `100.0` magenta).
    #[serde(skip_serializing_if = "is_zero")]
    pub tint: f32,
    /// Smart low-saturation color boost (`-100.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub vibrance: f32,
    /// Global saturation (`-100.0` monochrome .. `100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub saturation: f32,
    /// Global hue rotation in degrees (`-180.0..=180.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub hue: f32,

    // Tone curve
    /// Five tone-curve Y values (`0.0..=1.0`) at fixed X positions
    /// `[0.0, 0.25, 0.5, 0.75, 1.0]`.
    #[serde(skip_serializing_if = "is_identity_curve")]
    pub curve: [f32; 5],

    // Split toning
    /// Shadow tint hue in degrees (`0.0..=360.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub shadow_hue: f32,
    /// Shadow tint strength (`0.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub shadow_sat: f32,
    /// Highlight tint hue in degrees (`0.0..=360.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub highlight_hue: f32,
    /// Highlight tint strength (`0.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub highlight_sat: f32,
    /// Split-tone crossover balance (`-100.0` shadows .. `100.0` highlights).
    #[serde(skip_serializing_if = "is_zero")]
    pub split_balance: f32,

    // Effects
    /// Midtone local contrast / clarity (`-100.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub clarity: f32,
    /// Crispness / micro-contrast sharpening (`0.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub sharpen: f32,
    /// Edge vignette (`-100.0` dark corners .. `100.0` bright corners).
    #[serde(skip_serializing_if = "is_zero")]
    pub vignette: f32,
    /// Film grain intensity (`0.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub grain: f32,
    /// Matte black-floor lift (`0.0..=100.0`).
    #[serde(skip_serializing_if = "is_zero")]
    pub fade: f32,

    // Preset / compare / geometry / local masks
    /// Optional ID of the active preset (for example `"portra_400"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// Optional before/after split X coordinate (`0.0..=1.0`); `None` shows full graded image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_after: Option<f32>,
    /// Optional non-destructive crop and straighten rectangle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop: Option<CropRect>,
    /// Local feathered adjustment masks.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<AdjustMask>,
}

impl Default for PhotoGrade {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            temperature: 0.0,
            tint: 0.0,
            vibrance: 0.0,
            saturation: 0.0,
            hue: 0.0,
            curve: IDENTITY_CURVE,
            shadow_hue: 0.0,
            shadow_sat: 0.0,
            highlight_hue: 0.0,
            highlight_sat: 0.0,
            split_balance: 0.0,
            clarity: 0.0,
            sharpen: 0.0,
            vignette: 0.0,
            grain: 0.0,
            fade: 0.0,
            preset: None,
            before_after: None,
            crop: None,
            masks: Vec::new(),
        }
    }
}

impl PhotoGrade {
    /// Returns `true` if applying this grade produces zero visual change.
    pub fn is_identity(&self) -> bool {
        const EPS: f32 = 1e-5;
        let scalars_zero = self.exposure.abs() <= EPS
            && self.contrast.abs() <= EPS
            && self.highlights.abs() <= EPS
            && self.shadows.abs() <= EPS
            && self.whites.abs() <= EPS
            && self.blacks.abs() <= EPS
            && self.temperature.abs() <= EPS
            && self.tint.abs() <= EPS
            && self.vibrance.abs() <= EPS
            && self.saturation.abs() <= EPS
            && self.hue.abs() <= EPS
            && self.shadow_sat.abs() <= EPS
            && self.highlight_sat.abs() <= EPS
            && self.clarity.abs() <= EPS
            && self.sharpen.abs() <= EPS
            && self.vignette.abs() <= EPS
            && self.grain.abs() <= EPS
            && self.fade.abs() <= EPS;

        let curve_ok = self
            .curve
            .iter()
            .zip(IDENTITY_CURVE.iter())
            .all(|(a, b)| (a - b).abs() <= EPS);

        let crop_ok = self.crop.as_ref().is_none_or(CropRect::is_full);
        let masks_ok = self.masks.iter().all(AdjustMask::is_neutral);

        scalars_zero && curve_ok && crop_ok && masks_ok
    }

    /// Returns a sanitized copy with every numeric parameter clamped to its valid
    /// domain and non-finite floats replaced by their neutral defaults.
    pub fn clamped(&self) -> Self {
        let curve = [
            sanitize_f32(self.curve[0], IDENTITY_CURVE[0]).clamp(0.0, 1.0),
            sanitize_f32(self.curve[1], IDENTITY_CURVE[1]).clamp(0.0, 1.0),
            sanitize_f32(self.curve[2], IDENTITY_CURVE[2]).clamp(0.0, 1.0),
            sanitize_f32(self.curve[3], IDENTITY_CURVE[3]).clamp(0.0, 1.0),
            sanitize_f32(self.curve[4], IDENTITY_CURVE[4]).clamp(0.0, 1.0),
        ];
        Self {
            exposure: clean_zero(sanitize_f32(self.exposure, 0.0).clamp(-5.0, 5.0)),
            contrast: clean_zero(sanitize_f32(self.contrast, 0.0).clamp(-100.0, 100.0)),
            highlights: clean_zero(sanitize_f32(self.highlights, 0.0).clamp(-100.0, 100.0)),
            shadows: clean_zero(sanitize_f32(self.shadows, 0.0).clamp(-100.0, 100.0)),
            whites: clean_zero(sanitize_f32(self.whites, 0.0).clamp(-100.0, 100.0)),
            blacks: clean_zero(sanitize_f32(self.blacks, 0.0).clamp(-100.0, 100.0)),
            temperature: clean_zero(sanitize_f32(self.temperature, 0.0).clamp(-100.0, 100.0)),
            tint: clean_zero(sanitize_f32(self.tint, 0.0).clamp(-100.0, 100.0)),
            vibrance: clean_zero(sanitize_f32(self.vibrance, 0.0).clamp(-100.0, 100.0)),
            saturation: clean_zero(sanitize_f32(self.saturation, 0.0).clamp(-100.0, 100.0)),
            hue: clean_zero(sanitize_f32(self.hue, 0.0).clamp(-180.0, 180.0)),
            curve,
            shadow_hue: clean_zero(sanitize_f32(self.shadow_hue, 0.0).clamp(0.0, 360.0)),
            shadow_sat: clean_zero(sanitize_f32(self.shadow_sat, 0.0).clamp(0.0, 100.0)),
            highlight_hue: clean_zero(sanitize_f32(self.highlight_hue, 0.0).clamp(0.0, 360.0)),
            highlight_sat: clean_zero(sanitize_f32(self.highlight_sat, 0.0).clamp(0.0, 100.0)),
            split_balance: clean_zero(sanitize_f32(self.split_balance, 0.0).clamp(-100.0, 100.0)),
            clarity: clean_zero(sanitize_f32(self.clarity, 0.0).clamp(-100.0, 100.0)),
            sharpen: clean_zero(sanitize_f32(self.sharpen, 0.0).clamp(0.0, 100.0)),
            vignette: clean_zero(sanitize_f32(self.vignette, 0.0).clamp(-100.0, 100.0)),
            grain: clean_zero(sanitize_f32(self.grain, 0.0).clamp(0.0, 100.0)),
            fade: clean_zero(sanitize_f32(self.fade, 0.0).clamp(0.0, 100.0)),
            preset: self.preset.clone(),
            before_after: self
                .before_after
                .map(|v| clean_zero(sanitize_f32(v, 0.5).clamp(0.0, 1.0))),
            crop: self.crop.map(|c| c.clamped()),
            masks: self.masks.iter().map(AdjustMask::clamped).collect(),
        }
    }

    /// Packs the clamped grade into 12 `vec4<f32>` rows (192 bytes) matching the
    /// exact WGSL uniform buffer layout of `apply_photo_grade`.
    ///
    /// # Slot layout (`[[f32; 4]; 12]`, 192 bytes)
    /// - Row 0: `[exposure, contrast / 100, highlights / 100, shadows / 100]`
    /// - Row 1: `[whites / 100, blacks / 100, temperature / 100, tint / 100]`
    /// - Row 2: `[vibrance / 100, saturation / 100, hue_radians, fade / 100]`
    /// - Row 3: `[vignette / 100, grain / 100, clarity / 100, sharpen / 100]`
    /// - Row 4: `[curve[0], curve[1], curve[2], curve[3]]`
    /// - Row 5: `[curve[4], split_balance / 100, before_after.unwrap_or(-1.0), mask_enabled_flag]`
    /// - Row 6: `[shadow_rgb.r, shadow_rgb.g, shadow_rgb.b, shadow_sat / 100]`
    /// - Row 7: `[highlight_rgb.r, highlight_rgb.g, highlight_rgb.b, highlight_sat / 100]`
    /// - Row 8: `[mask_kind, mask_invert, mask_feather, mask_active]`
    ///   (`mask_kind`: `0.0` = Radial, `1.0` = Linear)
    /// - Row 9: `[mask_p0.x, mask_p0.y, mask_p1.x, mask_p1.y]`
    /// - Row 10: `[mask_exposure, mask_contrast / 100, mask_saturation / 100, mask_temperature / 100]`
    /// - Row 11: `[crop.x, crop.y, crop.w, crop.h]` (defaults to `[0.0, 0.0, 1.0, 1.0]`)
    pub fn pack_uniforms(&self) -> [[f32; 4]; 12] {
        let g = self.clamped();
        let sh_rgb = hue_deg_to_rgb(g.shadow_hue);
        let hi_rgb = hue_deg_to_rgb(g.highlight_hue);

        let active_mask = g.masks.iter().find(|m| !m.is_neutral());
        let mask_enabled = if active_mask.is_some() { 1.0 } else { 0.0 };

        let (row8, row9, row10) = match active_mask {
            Some(m) => {
                let kind_f = match m.kind {
                    MaskKind::Radial => 0.0,
                    MaskKind::Linear => 1.0,
                };
                let inv_f = if m.invert { 1.0 } else { 0.0 };
                (
                    [kind_f, inv_f, m.feather, 1.0],
                    [m.p0[0], m.p0[1], m.p1[0], m.p1[1]],
                    [
                        m.exposure,
                        m.contrast / 100.0,
                        m.saturation / 100.0,
                        m.temperature / 100.0,
                    ],
                )
            }
            None => ([0.0; 4], [0.0; 4], [0.0; 4]),
        };

        let crop = g.crop.unwrap_or_else(CropRect::full);
        let row11 = [crop.x, crop.y, crop.w, crop.h];

        [
            [
                g.exposure,
                g.contrast / 100.0,
                g.highlights / 100.0,
                g.shadows / 100.0,
            ],
            [
                g.whites / 100.0,
                g.blacks / 100.0,
                g.temperature / 100.0,
                g.tint / 100.0,
            ],
            [
                g.vibrance / 100.0,
                g.saturation / 100.0,
                g.hue.to_radians(),
                g.fade / 100.0,
            ],
            [
                g.vignette / 100.0,
                g.grain / 100.0,
                g.clarity / 100.0,
                g.sharpen / 100.0,
            ],
            [g.curve[0], g.curve[1], g.curve[2], g.curve[3]],
            [
                g.curve[4],
                g.split_balance / 100.0,
                g.before_after.unwrap_or(-1.0),
                mask_enabled,
            ],
            [sh_rgb[0], sh_rgb[1], sh_rgb[2], g.shadow_sat / 100.0],
            [hi_rgb[0], hi_rgb[1], hi_rgb[2], g.highlight_sat / 100.0],
            row8,
            row9,
            row10,
            row11,
        ]
    }

    /// Serializes the clamped grade to compact JSON suitable for `data-photo` and `prop:photo`.
    pub fn encode(&self) -> String {
        let clamped = self.clamped();
        serde_json::to_string(&clamped).unwrap_or_else(|_| "{}".to_string())
    }

    /// Parses a JSON string into a clamped [`PhotoGrade`].
    pub fn decode(raw: &str) -> Result<Self, PhotoError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(PhotoError::InvalidJson(
                "empty photo grade payload".to_string(),
            ));
        }
        let parsed: Self =
            serde_json::from_str(trimmed).map_err(|e| PhotoError::InvalidJson(e.to_string()))?;
        Ok(parsed.clamped())
    }
}

/// Converts a hue angle in degrees (`0.0..=360.0`) to a fully saturated RGB triple (`0.0..=1.0`).
pub(crate) fn hue_deg_to_rgb(hue_deg: f32) -> [f32; 3] {
    let h = hue_deg.rem_euclid(360.0) / 60.0;
    let x = 1.0 - (h.rem_euclid(2.0) - 1.0).abs();
    if h < 1.0 {
        [1.0, x, 0.0]
    } else if h < 2.0 {
        [x, 1.0, 0.0]
    } else if h < 3.0 {
        [0.0, 1.0, x]
    } else if h < 4.0 {
        [0.0, x, 1.0]
    } else if h < 5.0 {
        [x, 0.0, 1.0]
    } else {
        [1.0, 0.0, x]
    }
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

fn is_identity_curve(curve: &[f32; 5]) -> bool {
    *curve == IDENTITY_CURVE
}

fn sanitize_f32(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

fn clean_zero(v: f32) -> f32 {
    if v == 0.0 { 0.0 } else { v }
}
