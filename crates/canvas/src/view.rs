//! The viewport transform — pan and zoom.
//!
//! This is the whole of the "pan must reach stage five and nothing else" claim
//! (`0005-canvas-renderer.md`). A viewport change is a transform: no commit, no
//! layout, no instance rebuild. It becomes **one uniform write**, which is what
//! [`View::uniform`] produces.
//!
//! Keeping this a separate type from the scene is not tidiness. It is what makes
//! the claim checkable: a pan touches a `View` and nothing else can observe it.

/// Where the canvas is looking, in canvas space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Canvas-space point drawn at the slot's top-left corner.
    pub pan: [f32; 2],
    /// Canvas units per point. 1.0 is 100%.
    pub zoom: f32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            pan: [0.0, 0.0],
            zoom: 1.0,
        }
    }
}

/// Where the slot sits in the pass's target, as the effect seam reports it.
///
/// Mirrors the fields of Rune's `EffectSite` that we actually need, so
/// `crates/canvas` never names a `rune` type (D-006). The adapter in
/// `apps/desktop` does the translation, which is the whole of its job.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Slot top-left in target pixels.
    pub origin: [f32; 2],
    /// Slot size in target pixels.
    pub size: [f32; 2],
    /// Whole target size in pixels, for the clip-space division.
    pub viewport: [f32; 2],
    /// Device pixels per point.
    pub scale: f32,
    /// True when the pass's target encodes sRGB on write, so the shader must not.
    pub srgb_blend: bool,
}

/// The uniform the shader reads. 48 bytes, `std140`-friendly: three `vec4`s.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ViewUniform {
    /// Canvas-space → target-pixel scale, x and y, then translate, x and y.
    pub transform: [f32; 4],
    /// Target size in pixels, then the slot's own size.
    pub viewport: [f32; 4],
    /// `[0]` is 1.0 when the target encodes sRGB on write; `[1]` is animation
    /// time in seconds for live GPU shaders; `[2..4]` are padding.
    pub flags: [f32; 4],
}

impl View {
    /// Resolve this view against a slot placement.
    ///
    /// The slot origin is folded into the translate, so the shader needs no
    /// separate offset and a pan and a window move are the same write.
    #[must_use]
    pub fn uniform(&self, at: Placement) -> ViewUniform {
        let s = self.zoom * at.scale;
        ViewUniform {
            transform: [
                s,
                s,
                at.origin[0] - self.pan[0] * s,
                at.origin[1] - self.pan[1] * s,
            ],
            viewport: [at.viewport[0], at.viewport[1], at.size[0], at.size[1]],
            flags: [f32::from(u8::from(at.srgb_blend)), 0.0, 0.0, 0.0],
        }
    }

    /// The canvas-space rectangle currently visible, as `[x, y, w, h]`.
    ///
    /// This is what culling queries. It is in canvas space, not pixels, so it is
    /// independent of the device scale — a retina display must not change which
    /// nodes are considered visible.
    #[must_use]
    pub fn visible(&self, at: Placement) -> [f32; 4] {
        let zoom = if self.zoom <= 0.0 {
            f32::EPSILON
        } else {
            self.zoom
        };
        [
            self.pan[0],
            self.pan[1],
            at.size[0] / (zoom * at.scale),
            at.size[1] / (zoom * at.scale),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Placement = Placement {
        origin: [240.0, 36.0],
        size: [936.0, 864.0],
        viewport: [1200.0, 900.0],
        scale: 1.0,
        srgb_blend: false,
    };

    #[test]
    fn the_identity_view_puts_canvas_origin_at_the_slot_origin() {
        let u = View::default().uniform(AT);
        assert_eq!(u.transform, [1.0, 1.0, 240.0, 36.0]);
    }

    #[test]
    fn panning_only_moves_the_translate() {
        let a = View::default().uniform(AT);
        let b = View {
            pan: [100.0, 50.0],
            ..View::default()
        }
        .uniform(AT);
        assert_eq!(
            [a.transform[0], a.transform[1]],
            [b.transform[0], b.transform[1]],
            "a pan must not change scale"
        );
        assert_eq!([b.transform[2], b.transform[3]], [140.0, -14.0]);
    }

    /// The device scale multiplies zoom, so a retina window draws the same
    /// canvas-space region at twice the pixels.
    #[test]
    fn device_scale_multiplies_zoom_without_changing_what_is_visible() {
        let view = View {
            pan: [10.0, 20.0],
            zoom: 2.0,
        };
        let one = view.uniform(AT);
        let two = view.uniform(Placement { scale: 2.0, ..AT });
        assert_eq!(two.transform[0], one.transform[0] * 2.0);
        assert_eq!(
            view.visible(Placement { scale: 2.0, ..AT })[2] * 2.0,
            view.visible(AT)[2],
            "twice the device pixels covers half the canvas at the same zoom"
        );
    }

    #[test]
    fn visible_tracks_pan_and_zoom() {
        let v = View {
            pan: [10.0, 20.0],
            zoom: 2.0,
        };
        let r = v.visible(AT);
        assert_eq!([r[0], r[1]], [10.0, 20.0]);
        assert_eq!([r[2], r[3]], [468.0, 432.0]);
    }

    /// A zoom of zero would divide by zero and hand culling an infinite
    /// rectangle, which reads as "everything is visible" and stalls the frame.
    #[test]
    fn a_degenerate_zoom_does_not_divide_by_zero() {
        let r = View {
            pan: [0.0, 0.0],
            zoom: 0.0,
        }
        .visible(AT);
        assert!(r[2].is_finite() && r[3].is_finite());
    }
}
