//! Non-destructive crop rectangle, straighten angle, and aspect-ratio presets.

use serde::{Deserialize, Serialize};

/// Minimum normalized crop width or height (`1%` of the image extent).
const MIN_CROP_EXTENT: f32 = 0.01;

/// Built-in crop aspect ratio presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectPreset {
    /// Unconstrained freeform crop.
    #[default]
    Free,
    /// `1:1` square.
    Square1x1,
    /// `4:3` classic display / camera ratio.
    Classic4x3,
    /// `3:2` full-frame photography ratio.
    Photo3x2,
    /// `16:9` widescreen video ratio.
    Wide16x9,
    /// `4:5` portrait editorial / social ratio.
    Portrait4x5,
    /// `9:16` vertical story ratio.
    Story9x16,
}

impl AspectPreset {
    /// Returns the target `width / height` ratio, or `None` for [`AspectPreset::Free`].
    pub fn ratio(self) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Square1x1 => Some(1.0),
            Self::Classic4x3 => Some(4.0 / 3.0),
            Self::Photo3x2 => Some(3.0 / 2.0),
            Self::Wide16x9 => Some(16.0 / 9.0),
            Self::Portrait4x5 => Some(4.0 / 5.0),
            Self::Story9x16 => Some(9.0 / 16.0),
        }
    }

    /// Human-readable short label for inspector controls.
    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Square1x1 => "1:1",
            Self::Classic4x3 => "4:3",
            Self::Photo3x2 => "3:2",
            Self::Wide16x9 => "16:9",
            Self::Portrait4x5 => "4:5",
            Self::Story9x16 => "9:16",
        }
    }
}

/// Normalized crop region (`0.0..=1.0`) and straighten angle in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CropRect {
    /// Left edge in normalized image UV space (`0.0..=1.0`).
    pub x: f32,
    /// Top edge in normalized image UV space (`0.0..=1.0`).
    pub y: f32,
    /// Width in normalized image UV space (`0.01..=1.0`).
    pub w: f32,
    /// Height in normalized image UV space (`0.01..=1.0`).
    pub h: f32,
    /// Straighten / rotation angle in degrees (`-180.0..=180.0`).
    pub angle_deg: f32,
    /// Active aspect ratio preset.
    pub aspect: AspectPreset,
}

impl Default for CropRect {
    fn default() -> Self {
        Self::full()
    }
}

impl CropRect {
    /// Uncropped full-frame rectangle (`0, 0, 1, 1`, zero rotation).
    pub fn full() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
            angle_deg: 0.0,
            aspect: AspectPreset::Free,
        }
    }

    /// Computes the largest centered crop rectangle matching `aspect` inside an
    /// image of dimensions `img_w` by `img_h`.
    pub fn fit_aspect(aspect: AspectPreset, img_w: f32, img_h: f32) -> Self {
        let Some(target_ratio) = aspect.ratio() else {
            return Self {
                aspect,
                ..Self::full()
            };
        };
        if !img_w.is_finite() || !img_h.is_finite() || img_w <= 0.0 || img_h <= 0.0 {
            return Self {
                aspect,
                ..Self::full()
            };
        }

        let img_ratio = img_w / img_h;
        let (x, y, w, h) = if img_ratio > target_ratio {
            let w = (target_ratio / img_ratio).clamp(MIN_CROP_EXTENT, 1.0);
            ((1.0 - w) * 0.5, 0.0, w, 1.0)
        } else {
            let h = (img_ratio / target_ratio).clamp(MIN_CROP_EXTENT, 1.0);
            (0.0, (1.0 - h) * 0.5, 1.0, h)
        };

        Self {
            x,
            y,
            w,
            h,
            angle_deg: 0.0,
            aspect,
        }
    }

    /// Returns a sanitized copy with all fields clamped to valid ranges.
    pub fn clamped(&self) -> Self {
        let w = sanitize_f32(self.w, 1.0).clamp(MIN_CROP_EXTENT, 1.0);
        let h = sanitize_f32(self.h, 1.0).clamp(MIN_CROP_EXTENT, 1.0);
        let x = sanitize_f32(self.x, 0.0).clamp(0.0, (1.0 - w).max(0.0));
        let y = sanitize_f32(self.y, 0.0).clamp(0.0, (1.0 - h).max(0.0));
        let angle_deg = sanitize_f32(self.angle_deg, 0.0).clamp(-180.0, 180.0);
        Self {
            x,
            y,
            w,
            h,
            angle_deg,
            aspect: self.aspect,
        }
    }

    /// Returns `true` when this crop covers the entire image with zero rotation.
    pub fn is_full(&self) -> bool {
        const EPS: f32 = 1e-5;
        self.x.abs() <= EPS
            && self.y.abs() <= EPS
            && (self.w - 1.0).abs() <= EPS
            && (self.h - 1.0).abs() <= EPS
            && self.angle_deg.abs() <= EPS
    }
}

fn sanitize_f32(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}
