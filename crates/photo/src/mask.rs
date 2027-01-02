//! Local feathered adjustment masks (radial and linear gradients).

use serde::{Deserialize, Serialize};

/// Geometry type of a local adjustment mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskKind {
    /// Elliptical radial mask centered at `p0` with radii `p1`.
    #[default]
    Radial,
    /// Linear gradient mask transitioning from full strength at `p0` to zero at `p1`.
    Linear,
}

/// A local non-destructive adjustment mask with feathered falloff.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdjustMask {
    /// Stable mask identifier within the photo grade.
    pub id: String,
    /// Human-readable label shown in the masks list.
    pub name: String,
    /// Radial or linear mask geometry.
    pub kind: MaskKind,
    /// Inverts the evaluated mask weight (`1.0 - w`).
    pub invert: bool,
    /// Softness of the mask transition (`0.0` = hard edge, `1.0` = full feather).
    pub feather: f32,
    /// Anchor point: center `[cx, cy]` for [`MaskKind::Radial`], start `[x0, y0]` for [`MaskKind::Linear`].
    pub p0: [f32; 2],
    /// Extent point: radii `[rx, ry]` for [`MaskKind::Radial`], end `[x1, y1]` for [`MaskKind::Linear`].
    pub p1: [f32; 2],
    /// Local exposure offset in EV (`-5.0..=5.0`).
    pub exposure: f32,
    /// Local contrast offset (`-100.0..=100.0`).
    pub contrast: f32,
    /// Local saturation offset (`-100.0..=100.0`).
    pub saturation: f32,
    /// Local white-balance temperature offset (`-100.0..=100.0`).
    pub temperature: f32,
}

impl Default for AdjustMask {
    fn default() -> Self {
        Self {
            id: "mask_1".to_string(),
            name: "Mask 1".to_string(),
            kind: MaskKind::Radial,
            invert: false,
            feather: 0.5,
            p0: [0.5, 0.5],
            p1: [0.35, 0.35],
            exposure: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            temperature: 0.0,
        }
    }
}

impl AdjustMask {
    /// Creates a centered radial mask with the given center and radii.
    pub fn radial(
        id: impl Into<String>,
        name: impl Into<String>,
        center: [f32; 2],
        radii: [f32; 2],
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind: MaskKind::Radial,
            p0: center,
            p1: radii,
            ..Self::default()
        }
    }

    /// Creates a linear gradient mask from `start` (weight `1.0`) to `end` (weight `0.0`).
    pub fn linear(
        id: impl Into<String>,
        name: impl Into<String>,
        start: [f32; 2],
        end: [f32; 2],
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind: MaskKind::Linear,
            p0: start,
            p1: end,
            ..Self::default()
        }
    }

    /// Returns a sanitized copy with all numeric fields clamped to valid bounds.
    pub fn clamped(&self) -> Self {
        let p0 = [
            sanitize_f32(self.p0[0], 0.5).clamp(-2.0, 3.0),
            sanitize_f32(self.p0[1], 0.5).clamp(-2.0, 3.0),
        ];
        let p1 = match self.kind {
            MaskKind::Radial => [
                sanitize_f32(self.p1[0], 0.35).clamp(1e-3, 4.0),
                sanitize_f32(self.p1[1], 0.35).clamp(1e-3, 4.0),
            ],
            MaskKind::Linear => [
                sanitize_f32(self.p1[0], 0.5).clamp(-2.0, 3.0),
                sanitize_f32(self.p1[1], 1.0).clamp(-2.0, 3.0),
            ],
        };
        Self {
            id: self.id.clone(),
            name: self.name.clone(),
            kind: self.kind,
            invert: self.invert,
            feather: sanitize_f32(self.feather, 0.5).clamp(0.0, 1.0),
            p0,
            p1,
            exposure: sanitize_f32(self.exposure, 0.0).clamp(-5.0, 5.0),
            contrast: sanitize_f32(self.contrast, 0.0).clamp(-100.0, 100.0),
            saturation: sanitize_f32(self.saturation, 0.0).clamp(-100.0, 100.0),
            temperature: sanitize_f32(self.temperature, 0.0).clamp(-100.0, 100.0),
        }
    }

    /// Returns `true` when all local adjustment deltas are effectively zero.
    pub fn is_neutral(&self) -> bool {
        const EPS: f32 = 1e-5;
        self.exposure.abs() <= EPS
            && self.contrast.abs() <= EPS
            && self.saturation.abs() <= EPS
            && self.temperature.abs() <= EPS
    }

    /// Evaluates the smoothstep-feathered mask weight in `0.0..=1.0` at normalized
    /// coordinates `(u, v)`. Matches the WGSL `pg_mask_weight` function identically.
    pub fn weight_at(&self, u: f32, v: f32) -> f32 {
        let m = self.clamped();
        let kind_f = match m.kind {
            MaskKind::Radial => 0.0,
            MaskKind::Linear => 1.0,
        };
        eval_mask_weight([u, v], kind_f, m.invert, m.feather, m.p0, m.p1)
    }
}

/// Shared CPU mask weight kernel matching WGSL `pg_mask_weight`.
pub(crate) fn eval_mask_weight(
    uv: [f32; 2],
    kind_f: f32,
    invert: bool,
    feather: f32,
    p0: [f32; 2],
    p1: [f32; 2],
) -> f32 {
    let f = feather.clamp(0.0, 1.0);
    let mut w = if kind_f < 0.5 {
        let rx = p1[0].max(1e-4);
        let ry = p1[1].max(1e-4);
        let dx = (uv[0] - p0[0]) / rx;
        let dy = (uv[1] - p0[1]) / ry;
        let dist = (dx * dx + dy * dy).sqrt();
        if f <= 1e-5 {
            if dist <= 1.0 { 1.0 } else { 0.0 }
        } else {
            1.0 - smoothstep_exact(1.0 - f, 1.0, dist)
        }
    } else {
        let dir_x = p1[0] - p0[0];
        let dir_y = p1[1] - p0[1];
        let len_sq = dir_x * dir_x + dir_y * dir_y;
        if len_sq < 1e-8 {
            0.0
        } else {
            let proj = ((uv[0] - p0[0]) * dir_x + (uv[1] - p0[1]) * dir_y) / len_sq;
            if f <= 1e-5 {
                if proj <= 0.5 { 1.0 } else { 0.0 }
            } else {
                let half_span = 0.5 * f;
                1.0 - smoothstep_exact(0.5 - half_span, 0.5 + half_span, proj)
            }
        }
    };
    if invert {
        w = 1.0 - w;
    }
    w.clamp(0.0, 1.0)
}

/// Deterministic smoothstep matching WGSL `pg_smoothstep`.
pub(crate) fn smoothstep_exact(edge0: f32, edge1: f32, x: f32) -> f32 {
    let denom = (edge1 - edge0).max(1e-5);
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sanitize_f32(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}
