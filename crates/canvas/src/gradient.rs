//! Gradient paint, in the terms the shader reads.
//!
//! This is the GPU half of the Fill section's gradients: a resolved shape,
//! up to three stops, and the `background-blend-mode` that composites the
//! gradient over the node's solid fill. It knows nothing about classes or
//! themes; `crates/client` resolves those and the flatten maps its types
//! onto these (this crate must stay document-free, like `canvas::Blend`).
//!
//! **Interpolation is in Oklab, premultiplied**, because that is what the
//! document format's CSS actually says: Tailwind v4 emits every gradient
//! utility with `in oklab` (behind an `@supports (in lab, ...)` that every
//! browser we compare against passes), and CSS interpolates gradient stops
//! with premultiplied alpha in the chosen space. A shader that mixed sRGB
//! bytes would repaint every Tailwind document's midpoints.

use crate::scene::PaintRec;

/// The gradient's shape. Angles are **radians**, CSS convention: 0 points
/// up, positive turns clockwise, in the node's own unrotated frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// `linear-gradient(<angle>, ...)`. A `to corner` form arrives here as
    /// the angle the flatten computed from the solved box, since CSS aims a
    /// corner gradient perpendicular to the neighbouring diagonal.
    Linear { angle: f32 },
    /// `radial-gradient(...)` in its CSS default: a farthest-corner ellipse
    /// centred in the box.
    Radial,
    /// `conic-gradient(from <angle>, ...)` at the box's centre.
    Conic { from: f32 },
}

/// How the gradient layer blends with the solid fill beneath it,
/// CSS `background-blend-mode`. The discriminants are the shader's switch:
/// a renumbering here draws a different design, which is why
/// [`LayerBlend::index`] is pinned by a test.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum LayerBlend {
    #[default]
    Normal = 0,
    Multiply = 1,
    Screen = 2,
    Overlay = 3,
    Darken = 4,
    Lighten = 5,
    ColorDodge = 6,
    ColorBurn = 7,
    HardLight = 8,
    SoftLight = 9,
    Difference = 10,
    Exclusion = 11,
    Hue = 12,
    Saturation = 13,
    Color = 14,
    Luminosity = 15,
}

impl LayerBlend {
    /// The mode's word in the paint record.
    #[must_use]
    pub const fn index(self) -> f32 {
        self as u32 as f32
    }
}

/// A gradient fill: what rows 1 through 5 of a [`PaintRec`] carry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    pub kind: Kind,
    /// Stop colours, straight (non-premultiplied) sRGB, 0..=1. Only the
    /// first [`Gradient::count`] are read.
    pub stops: [[f32; 4]; 3],
    /// Stop positions along the line, 0..=1, non-decreasing. The resolver
    /// already clamped them the way CSS does.
    pub positions: [f32; 3],
    /// 2 or 3. Zero is "not a gradient" in the record's encoding, which is
    /// why writing one with fewer than two stops is a caller bug.
    pub count: u32,
    /// `background-blend-mode` between the solid fill and this gradient.
    pub blend: LayerBlend,
    /// The node's composed group opacity. It rides here rather than in the
    /// fill's alpha because fading each background layer separately and
    /// *then* compositing them is not CSS: the layers composite at full
    /// strength and the result fades once, in the shader.
    pub opacity: f32,
}

impl Gradient {
    /// Write this gradient into the rows of `rec` that gradients own
    /// (1 through 5; see the layout table on [`PaintRec`]).
    pub fn write(&self, rec: &mut PaintRec) {
        let (kind, angle) = match self.kind {
            Kind::Linear { angle } => (1.0, angle),
            Kind::Radial => (2.0, 0.0),
            Kind::Conic { from } => (3.0, from),
        };
        rec.words[1] = [kind, angle, self.opacity, self.blend.index()];
        rec.words[2] = self.stops[0];
        rec.words[3] = self.stops[1];
        rec.words[4] = self.stops[2];
        rec.words[5] = [
            self.positions[0],
            self.positions[1],
            self.positions[2],
            self.count as f32,
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_stop() -> Gradient {
        Gradient {
            kind: Kind::Linear { angle: 0.5 },
            stops: [[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0], [0.0; 4]],
            positions: [0.0, 1.0, 0.0],
            count: 2,
            blend: LayerBlend::Normal,
            opacity: 1.0,
        }
    }

    /// The rows a gradient writes, and nothing else: row 0 (borders) and
    /// rows 6 to 7 (shadows) belong to other features and must come through
    /// untouched.
    #[test]
    fn a_gradient_writes_exactly_its_own_rows() {
        let mut rec = PaintRec::default();
        rec.words[0] = [1.0, 2.0, 3.0, 4.0];
        rec.words[6] = [9.0; 4];
        rec.words[7] = [8.0; 4];
        two_stop().write(&mut rec);
        assert_eq!(rec.words[0], [1.0, 2.0, 3.0, 4.0], "borders untouched");
        assert_eq!(rec.words[6], [9.0; 4], "shadow row untouched");
        assert_eq!(rec.words[7], [8.0; 4], "shadow row untouched");
        assert_eq!(rec.words[1], [1.0, 0.5, 1.0, 0.0]);
        assert_eq!(rec.words[2], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(rec.words[3], [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(rec.words[5], [0.0, 1.0, 0.0, 2.0]);
    }

    #[test]
    fn each_kind_has_its_word_and_carries_its_angle() {
        let mut rec = PaintRec::default();
        Gradient {
            kind: Kind::Radial,
            ..two_stop()
        }
        .write(&mut rec);
        assert_eq!(rec.words[1][0], 2.0);
        Gradient {
            kind: Kind::Conic { from: 1.25 },
            ..two_stop()
        }
        .write(&mut rec);
        assert_eq!(rec.words[1][0], 3.0);
        assert_eq!(rec.words[1][1], 1.25);
    }

    /// The shader's switch is written against these numbers; a renumbered
    /// enum would paint multiply where the document said screen.
    #[test]
    fn the_blend_indices_are_pinned() {
        let modes = [
            (LayerBlend::Normal, 0.0),
            (LayerBlend::Multiply, 1.0),
            (LayerBlend::Screen, 2.0),
            (LayerBlend::Overlay, 3.0),
            (LayerBlend::Darken, 4.0),
            (LayerBlend::Lighten, 5.0),
            (LayerBlend::ColorDodge, 6.0),
            (LayerBlend::ColorBurn, 7.0),
            (LayerBlend::HardLight, 8.0),
            (LayerBlend::SoftLight, 9.0),
            (LayerBlend::Difference, 10.0),
            (LayerBlend::Exclusion, 11.0),
            (LayerBlend::Hue, 12.0),
            (LayerBlend::Saturation, 13.0),
            (LayerBlend::Color, 14.0),
            (LayerBlend::Luminosity, 15.0),
        ];
        for (mode, index) in modes {
            assert_eq!(mode.index(), index, "{mode:?}");
        }
    }

    #[test]
    fn opacity_and_blend_ride_in_row_one() {
        let mut rec = PaintRec::default();
        Gradient {
            blend: LayerBlend::Multiply,
            opacity: 0.5,
            ..two_stop()
        }
        .write(&mut rec);
        assert_eq!(rec.words[1][2], 0.5);
        assert_eq!(rec.words[1][3], 1.0);
    }
}
