//! Drop and inner shadows: the geometry, before the shader's math.
//!
//! The rendering is the analytic rounded-rectangle Gaussian approximation
//! (Evan Wallace's technique): per fragment, a closed-form 1D Gaussian
//! integral along x via an erf approximation, numerically integrated along y
//! with four Gaussian-weighted samples. `canvas.wgsl` holds the math; this
//! file holds the geometry both the desktop flatten and the goldens need to
//! agree on, so the two cannot grow the quad by different amounts.
//!
//! **The sigma convention:** CSS's blur radius is twice the Gaussian's
//! standard deviation, so `sigma = blur / 2` ([`sigma`]). The falloff is
//! effectively gone past three sigma, so a shadow quad is the shadowed box
//! expanded by [`pad`] = 3 sigma on every side; expanding less would crop the
//! falloff at the quad's edge, visibly, as a hard line in the penumbra.

use crate::scene::Node;

/// A node's part in the shadow work. The field every [`Node`] carries;
/// [`Shadow::None`] is what every node was before shadows existed, and a
/// node carrying it emits all-zero shadow rows, byte-identical paint words.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Shadow {
    /// Not involved: no shadow rows are written.
    #[default]
    None,
    /// This node *is* a drop-shadow quad: its rect is the shadowed box grown
    /// by the spread and then by `pad` on every side, its radii are the
    /// shadowed box's (spread-adjusted), and its fill is the shadow colour.
    /// The shader recovers the inner box from `pad` and shades the Gaussian
    /// falloff; everything else about the quad (rotation, clip, culling)
    /// rides the ordinary node path.
    Quad {
        /// Gaussian standard deviation, canvas units. CSS blur / 2.
        sigma: f32,
        /// How far the quad extends past the shadowed box, canvas units.
        pad: f32,
    },
    /// Inner shadows, shaded on this node's own fragment: inside the box,
    /// darkening toward the edges, composited over the fill before the
    /// border. **Up to two layers**, which is one more than any Tailwind v4
    /// `--inset-shadow-*` token carries; a layer with zero alpha is absent.
    Inner([InnerShadow; 2]),
}

/// One inner (`inset`) shadow layer.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct InnerShadow {
    /// Offset `[dx, dy]`, canvas units, CSS's first two lengths.
    pub offset: [f32; 2],
    /// Gaussian standard deviation, canvas units. CSS blur / 2.
    pub sigma: f32,
    /// CSS spread: positive grows the shadow inward.
    pub spread: f32,
    /// Straight (non-premultiplied) sRGB RGBA. Zero alpha means no layer.
    pub colour: [f32; 4],
}

impl InnerShadow {
    /// The absent layer: all zeroes, which the shader skips.
    pub const NONE: Self = Self {
        offset: [0.0; 2],
        sigma: 0.0,
        spread: 0.0,
        colour: [0.0; 4],
    };
}

/// CSS blur radius to Gaussian standard deviation: the spec defines the blur
/// as "a Gaussian blur with a standard deviation equal to half the blur
/// radius".
#[must_use]
pub fn sigma(blur: f32) -> f32 {
    blur / 2.0
}

/// How far past the shadowed box the falloff needs room, canvas units.
///
/// Three sigma: the Gaussian carries 99.7% of its weight inside it, and the
/// shader's own integral stops there too, so a bigger quad would shade
/// nothing in the extra ring.
#[must_use]
pub fn pad(sigma: f32) -> f32 {
    3.0 * sigma
}

/// The quad a drop shadow paints, built from the node it belongs to.
///
/// One constructor shared by the desktop flatten and the goldens, so the two
/// cannot disagree about where a shadow lands:
///
/// - the shadowed box is `rect` moved by `offset` and grown by `spread` on
///   every side; the quad is that box expanded by [`pad`] so the falloff has
///   room;
/// - a rotated node turns its shadow with it: CSS transforms the element and
///   its shadow as one, and a rigid rotation of an offset box is the same box
///   rotated about its own centre with its centre carried through the turn,
///   which is exactly what the shader's own-centre pivot needs;
/// - each radius grows by the spread when the corner is round and stays
///   sharp when it is zero, Chrome's own behaviour for small radii
///   approximated with the straight `r + spread` (the spec's cubic easing
///   for `r < spread` is not matched; the difference is subpixel at the
///   radii documents actually use).
///
/// The caller passes the clip the node itself is cut to, because a clipped
/// node's shadow is clipped by the same ancestor rect.
#[must_use]
pub fn quad(
    rect: [f32; 4],
    radii: [f32; 4],
    angle: f32,
    offset: [f32; 2],
    blur: f32,
    spread: f32,
    colour: [f32; 4],
    clip: Option<[f32; 4]>,
) -> Node {
    let sigma = sigma(blur);
    let pad = pad(sigma);
    let centre = [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0];
    // The offset turns with the node: pre-transform lengths, like CSS.
    let (sin, cos) = angle.sin_cos();
    let moved = [
        offset[0].mul_add(cos, -(offset[1] * sin)) + centre[0],
        offset[0].mul_add(sin, offset[1] * cos) + centre[1],
    ];
    // The shadowed box grows by the spread; it never inverts, a spread more
    // negative than the half-extent leaves a zero-size box and no shadow.
    let half = [
        (rect[2] / 2.0 + spread).max(0.0),
        (rect[3] / 2.0 + spread).max(0.0),
    ];
    let mut grown = [0.0f32; 4];
    for (out, r) in grown.iter_mut().zip(radii) {
        // A sharp corner stays sharp however far the shadow spreads.
        *out = if r > 0.0 { (r + spread).max(0.0) } else { 0.0 };
    }
    Node {
        rect: [
            moved[0] - half[0] - pad,
            moved[1] - half[1] - pad,
            2.0f32.mul_add(pad, half[0] * 2.0),
            2.0f32.mul_add(pad, half[1] * 2.0),
        ],
        radii: grown,
        angle,
        fill: colour,
        shadow: Shadow::Quad { sigma, pad },
        clip,
        ..Node::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: [f32; 4] = [100.0, 100.0, 80.0, 60.0];

    #[test]
    fn the_sigma_convention_is_half_the_css_blur() {
        assert_eq!(sigma(12.0), 6.0);
        assert_eq!(pad(6.0), 18.0);
    }

    /// The quad is the shadowed box grown by spread then by 3 sigma, centred
    /// where the offset put it.
    #[test]
    fn the_quad_grows_by_spread_and_three_sigma() {
        let n = quad(
            RECT,
            [8.0; 4],
            0.0,
            [4.0, 10.0],
            12.0, // sigma 6, pad 18
            2.0,
            [0.0, 0.0, 0.0, 0.5],
            None,
        );
        // Centre (140, 130) moved by the offset to (144, 140); half extents
        // (40+2, 30+2) plus pad 18 on each side.
        assert_eq!(n.rect, [144.0 - 60.0, 140.0 - 50.0, 120.0, 100.0]);
        assert_eq!(n.radii, [10.0; 4], "a round corner grows by the spread");
        assert_eq!(
            n.shadow,
            Shadow::Quad {
                sigma: 6.0,
                pad: 18.0
            }
        );
        assert_eq!(n.fill, [0.0, 0.0, 0.0, 0.5]);
        assert_eq!(n.border_widths, [0.0; 4], "a shadow has no border");
    }

    #[test]
    fn a_sharp_corner_stays_sharp_under_spread() {
        let n = quad(RECT, [0.0; 4], 0.0, [0.0; 2], 8.0, 6.0, [0.0; 4], None);
        assert_eq!(n.radii, [0.0; 4]);
    }

    /// A rotated node's shadow turns with it: the offset is a pre-transform
    /// length, so a quarter turn sends a +x offset down the +y axis.
    #[test]
    fn the_offset_turns_with_the_node() {
        let n = quad(
            RECT,
            [0.0; 4],
            core::f32::consts::FRAC_PI_2,
            [10.0, 0.0],
            0.0,
            0.0,
            [0.0, 0.0, 0.0, 1.0],
            None,
        );
        let centre = [n.rect[0] + n.rect[2] / 2.0, n.rect[1] + n.rect[3] / 2.0];
        assert!((centre[0] - 140.0).abs() < 1e-4);
        assert!((centre[1] - 140.0).abs() < 1e-4, "the offset went down");
        assert_eq!(n.angle, core::f32::consts::FRAC_PI_2);
    }

    /// The quad's cull bounds are its own expanded rect: the falloff is in
    /// the rect, not discovered in the shader, so culling needs no special
    /// case for shadows.
    #[test]
    fn culling_sees_the_expanded_rect() {
        let n = quad(RECT, [0.0; 4], 0.0, [0.0; 2], 12.0, 0.0, [0.0; 4], None);
        let b = n.bounds();
        assert_eq!(b, [100.0 - 18.0, 100.0 - 18.0, 198.0, 178.0]);
    }

    /// A clipped node's shadow is clipped by the same rect.
    #[test]
    fn the_quad_carries_the_nodes_clip() {
        let clip = Some([90.0, 90.0, 200.0, 200.0]);
        let n = quad(RECT, [0.0; 4], 0.0, [0.0; 2], 4.0, 0.0, [0.0; 4], clip);
        assert_eq!(n.clip, clip);
    }
}
