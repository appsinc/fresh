//! Layer and backdrop blur: the geometry and the LOD rule, before the passes.
//!
//! The rendering is a separable two-pass Gaussian over an offscreen copy of
//! the blurred content: `blur_pass.rs` owns the GPU plumbing and `blur.wgsl`
//! the arithmetic; this file holds what both the desktop flatten and the
//! goldens must agree on, the same division `shadow.rs` uses.
//!
//! # The sigma convention
//!
//! **CSS's `blur(<length>)` parameter is already a standard deviation**
//! (Filter Effects: "a Gaussian blur with the given standard deviation"), so
//! [`Node::blur`](crate::Node::blur) carries the resolved length unhalved.
//! This is deliberately different from `box-shadow`, whose blur radius is
//! twice the deviation (`shadow::sigma`); the two specs disagree and the
//! renderer follows each where it applies. The falloff is effectively gone
//! past three sigma, so the offscreen region is the blurred box expanded by
//! [`pad`] = 3 sigma on every side.
//!
//! # The LOD rule
//!
//! A Gaussian at full resolution costs `2 * (3 sigma)` taps per pixel per
//! pass, which at `blur-3xl` (64px) would be 384 samples per fragment. So:
//! **full resolution carries at most [`FULL_RES_SIGMA`] (8px) of deviation;
//! past it the region renders at `1/k` scale and blurs `sigma / k` there**,
//! with `k` the smallest power of two that brings the per-pass deviation
//! under the cap, capped at [`MAX_LOD`]. Downsampling then blurring is close
//! to the full Gaussian (the mip-blur argument: a box-downsample composed
//! with a Gaussian at scale has nearly the same transfer function), and the
//! bilinear upsample at composite hides the grid. The approximation error
//! lives in frequencies the blur was about to destroy anyway, which is why
//! the Chrome-diffed goldens pass at token radii.
//!
//! # What this is honest about (the cuts, stated)
//!
//! - **Layer blur applies to the node's own box painting** — fill, gradient,
//!   border, inner shadows — not to its text or its descendants. CSS blurs
//!   the element and its whole subtree as one offscreen group; here children
//!   and glyphs are separate instances and paint sharp on top. A leaf box
//!   (the common decorative case, and every golden) is identical to CSS.
//! - **A layer-blurred node's drop shadow stays sharp**: CSS blurs the
//!   element's shadow with it, ours is its own quad painted beneath.
//! - **Backdrop blur samples what this scene painted before the node**, over
//!   transparency. A browser blurs the full backdrop including the page
//!   behind; wherever earlier instances cover the region (glass over
//!   artwork, the case the feature exists for) the two agree, and where
//!   nothing was painted the patch is transparent and the sharp frame shows
//!   through.
//! - **A blurred node composites source-over.** `mix-blend-*` on the same
//!   node is ignored by the composite rather than approximated.
//! - **At most [`MAX_JOBS`] blurred nodes per scene** are rendered; nodes
//!   past the cap paint sharp. Documented rather than silent, per the
//!   budget rules.

/// The per-pass deviation cap, in device pixels, past which the LOD
/// downsamples. See the module docs for the rule and its justification.
pub const FULL_RES_SIGMA: f32 = 8.0;

/// The largest downsample factor. At 16 the cap covers sigma 128px at the
/// maximum zoom the editor allows; past it the pass clamps rather than
/// allocating a texture too coarse to mask with.
pub const MAX_LOD: u32 = 16;

/// How many blur jobs one scene may carry. Each is two textures and three
/// passes; a scene full of frosted glass should degrade to sharp nodes, not
/// to an out-of-memory frame.
pub const MAX_JOBS: usize = 16;

/// How far past the blurred box the falloff needs room, canvas units.
/// Three sigma, same argument as `shadow::pad`.
#[must_use]
pub fn pad(sigma: f32) -> f32 {
    3.0 * sigma
}

/// The downsample factor for a deviation of `sigma_px` device pixels: the
/// smallest power of two bringing the per-pass deviation under
/// [`FULL_RES_SIGMA`], capped at [`MAX_LOD`].
#[must_use]
pub fn lod(sigma_px: f32) -> u32 {
    let mut k = 1u32;
    while sigma_px / k as f32 > FULL_RES_SIGMA && k < MAX_LOD {
        k *= 2;
    }
    k
}

/// One blurred node's work order, carried on the draw list beside the
/// instances. `at` indexes the same (culled) instance list the runs
/// partition, so a job and its node cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlurJob {
    /// The instance this job belongs to.
    pub at: u32,
    /// Gaussian standard deviation, canvas units. CSS `blur()`'s own value.
    pub sigma: f32,
    /// Backdrop blur (sample what was painted before, mask to the node's
    /// rounded box) rather than layer blur (blur the node's own painting).
    pub backdrop: bool,
    /// The node's rect, canvas units, for the backdrop mask.
    pub rect: [f32; 4],
    /// The node's corner radii, for the same mask.
    pub radii: [f32; 4],
    /// The node's composed rotation, radians.
    pub angle: f32,
    /// The clip the node is cut to, `[x0, y0, x1, y1]`; zero extent is
    /// unclipped, the GPU word's own encoding.
    pub clip: [f32; 4],
    /// The offscreen region, `[x, y, w, h]` canvas units: the node's rotated
    /// bounds padded by [`pad`], which is where the falloff (layer) or the
    /// farthest sample a masked pixel reads (backdrop) ends.
    pub region: [f32; 4],
}

/// The axis-aligned bounds of a rect rotated about its own centre: the same
/// arithmetic as `Node::bounds`, shared so a job's region cannot disagree
/// with the cull.
#[must_use]
pub fn rotated_bounds(rect: [f32; 4], angle: f32) -> [f32; 4] {
    let (hw, hh) = (rect[2] / 2.0, rect[3] / 2.0);
    let (cx, cy) = (rect[0] + hw, rect[1] + hh);
    let (sin, cos) = (angle.sin().abs(), angle.cos().abs());
    let ex = hw.mul_add(cos, hh * sin);
    let ey = hw.mul_add(sin, hh * cos);
    [cx - ex, cy - ey, cx + ex, cy + ey]
}

impl BlurJob {
    /// Build a job for a node, computing the padded region.
    #[must_use]
    pub fn of(
        at: u32,
        sigma: f32,
        backdrop: bool,
        rect: [f32; 4],
        radii: [f32; 4],
        angle: f32,
        clip: Option<[f32; 4]>,
    ) -> Self {
        let b = rotated_bounds(rect, angle);
        let pad = pad(sigma);
        Self {
            at,
            sigma,
            backdrop,
            rect,
            radii,
            angle,
            clip: clip.unwrap_or([0.0; 4]),
            region: [
                b[0] - pad,
                b[1] - pad,
                (b[2] - b[0]) + 2.0 * pad,
                (b[3] - b[1]) + 2.0 * pad,
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sigma_convention_is_the_css_value_itself() {
        // `filter: blur(8px)` is sigma 8, not 4: the Filter Effects spec
        // names its parameter a standard deviation, where box-shadow's blur
        // radius is twice one. A halving here would draw every blur at half
        // strength and pass every test that does not pin this.
        assert_eq!(pad(8.0), 24.0);
    }

    #[test]
    fn the_lod_rule_is_the_smallest_power_of_two_under_the_cap() {
        assert_eq!(lod(0.5), 1);
        assert_eq!(lod(8.0), 1);
        assert_eq!(lod(8.1), 2);
        assert_eq!(lod(16.0), 2);
        assert_eq!(lod(24.0), 4, "24/2 is still over the 8px cap");
        assert_eq!(lod(64.0), 8);
        assert_eq!(lod(128.0), 16);
        assert_eq!(lod(10_000.0), 16, "the factor is capped, not unbounded");
    }

    #[test]
    fn the_region_is_the_bounds_padded_by_three_sigma() {
        let job = BlurJob::of(
            3,
            4.0,
            false,
            [100.0, 50.0, 80.0, 60.0],
            [0.0; 4],
            0.0,
            None,
        );
        assert_eq!(job.region, [88.0, 38.0, 104.0, 84.0]);
        assert_eq!(job.at, 3);
        assert_eq!(job.clip, [0.0; 4], "unclipped is the zero word");
    }

    #[test]
    fn a_rotated_node_pads_its_turned_bounds() {
        let rect = [0.0, 0.0, 100.0, 100.0];
        let job = BlurJob::of(
            0,
            2.0,
            true,
            rect,
            [8.0; 4],
            core::f32::consts::FRAC_PI_4,
            Some([1.0, 2.0, 3.0, 4.0]),
        );
        // A square turned 45 degrees spans sqrt(2) times its side.
        let span = 100.0 * core::f32::consts::SQRT_2;
        assert!((job.region[2] - (span + 12.0)).abs() < 1e-3);
        assert!(job.backdrop);
        assert_eq!(job.clip, [1.0, 2.0, 3.0, 4.0]);
    }
}
