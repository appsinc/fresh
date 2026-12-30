//! The node store, and the instances it emits.
//!
//! Deliberately small for the spike: a flat list of rounded rectangles. What it
//! establishes is the *shape* of the pipeline stage — nodes are ours, instances
//! are Rune's ABI, and culling happens between them.
//!
//! The instance format is `rune_paint::Instance`, the **128-byte ABI**, because
//! `0005-canvas-renderer.md` puts T1 at *"emit `rune-paint::Instance` quads"* and
//! T3 at an own primitive format. Emitting Rune's ABI from the start keeps the
//! T1 → T3 door open: the same buffer can be handed to Rune's own pipeline later
//! without re-emitting it.

use alloc::vec::Vec;

use rune_paint::Instance;

/// The `params[1]` values our shader branches on, from `rune_paint`'s ABI.
///
/// Taken from the shared constants rather than written as numbers, so a change
/// on Rune's side is a compile error here instead of glyphs rendering as
/// rectangles.
use rune_paint::{KIND_GLYPH, KIND_RECT};

use crate::view::{Placement, View};

/// One canvas node. Rounded rectangle, optional border — which is most of what
/// HTML and Tailwind content actually is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Node {
    /// `[x, y, w, h]` in canvas space.
    pub rect: [f32; 4],
    /// Corner radii in canvas units: top-left, top-right, bottom-right,
    /// bottom-left. The same order CSS's `border-radius` shorthand and
    /// rune-paint's own shader read, and the order `canvas.wgsl`'s quadrant
    /// select depends on.
    pub radii: [f32; 4],
    /// Rotation about the rect's own centre, radians, clockwise positive:
    /// CSS's `rotate()` in the same y-down space. The *composed* angle: a
    /// child of a rotated frame arrives here already carrying its ancestors'
    /// turns, with `rect` centred where the composition put it.
    pub angle: f32,
    /// Straight (non-premultiplied) RGBA, 0..=1.
    pub fill: [f32; 4],
    /// Border width in canvas units. Zero draws no border.
    pub border_width: f32,
    pub border: [f32; 4],
    /// The rectangle this node is cut to, `[x0, y0, x1, y1]` in canvas space,
    /// when an `overflow-hidden` ancestor clips it. `None` draws unclipped.
    ///
    /// **Never an empty rectangle.** The flatten skips a node whose clip has
    /// no area rather than emitting one, because the GPU word encodes "no
    /// clip" as all zeroes and an empty rect would collide with it.
    pub clip: Option<[f32; 4]>,
    /// An atlas rectangle, `[u0, v0, u1, v1]`, when this node is a glyph.
    ///
    /// **`None` is a rounded rect, which is what almost everything is.** A
    /// glyph is the same quad with its coverage sampled out of the atlas
    /// instead of computed from a distance field, so it rides the same
    /// instance buffer and the same draw call: text that needed its own pass
    /// would be text that cannot interleave with the boxes it sits in.
    pub glyph: Option<[f32; 4]>,
}

impl Node {
    /// `[x0, y0, x1, y1]` — the node's bounds, for culling.
    ///
    /// **The AABB of the rotated corners**, not the rect itself: a turned node
    /// reaches past its unrotated box, and a cull that used the box would drop
    /// a node whose corner is plainly on screen. The half-extents of a rect
    /// rotated about its centre are `|hw cos| + |hh sin|` by `|hw sin| +
    /// |hh cos|`, which collapses to the rect exactly when the angle is zero.
    #[must_use]
    pub fn bounds(&self) -> [f32; 4] {
        let (hw, hh) = (self.rect[2] / 2.0, self.rect[3] / 2.0);
        let (cx, cy) = (self.rect[0] + hw, self.rect[1] + hh);
        let (sin, cos) = (self.angle.sin().abs(), self.angle.cos().abs());
        let ex = hw.mul_add(cos, hh * sin);
        let ey = hw.mul_add(sin, hh * cos);
        [cx - ex, cy - ey, cx + ex, cy + ey]
    }

    /// This node as a Rune instance.
    ///
    /// Only the words our shader reads are filled. `fade` stays zero: a layer
    /// record may leave it zero, and writing a fade word we do not understand
    /// would be worse than leaving it blank. `clip` all-zero is the ABI's own
    /// "no clip", which is why an unclipped node writes exactly that.
    #[must_use]
    pub fn instance(&self) -> Instance {
        Instance {
            rect: self.rect,
            radii: self.radii,
            fill: self.fill,
            border: self.border,
            // border width, kind, rotation, glyph coverage exponent.
            //
            // **`params[2]` is shadow sigma in Rune's ABI** and the rotation
            // angle in ours: our shader never reads a sigma and our scene
            // never writes one, so the word is free. If these instances are
            // ever handed to Rune's own pipeline (the T1 to T3 door), the
            // angle moves words first.
            params: [
                self.border_width,
                if self.glyph.is_some() {
                    KIND_GLYPH
                } else {
                    KIND_RECT
                },
                self.angle,
                0.0,
            ],
            uv: self.glyph.unwrap_or([0.0; 4]),
            clip: self.clip.unwrap_or([0.0; 4]),
            fade: [0; 4],
        }
    }
}

/// The canvas's nodes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    nodes: Vec<Node>,
}

impl Scene {
    #[must_use]
    pub const fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    pub fn push(&mut self, node: Node) {
        self.nodes.push(node);
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[must_use]
    pub fn nodes_mut(&mut self) -> &mut [Node] {
        &mut self.nodes
    }

    /// The nodes, for reading.
    #[must_use]
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// Every node as an instance, unculled. The exact path.
    #[must_use]
    pub fn instances(&self) -> Vec<Instance> {
        self.nodes.iter().map(Node::instance).collect()
    }

    /// Instances for the nodes the view can see.
    ///
    /// A linear scan, and that is a deliberate starting point rather than an
    /// oversight: `0005-canvas-renderer.md` puts a spatial index first in its
    /// list of techniques, and the point of measuring before building it is that
    /// the index has to beat *something*. This is the something.
    #[must_use]
    pub fn visible_instances(&self, view: &View, at: Placement) -> Vec<Instance> {
        let [vx, vy, vw, vh] = view.visible(at);
        let visible = [vx, vy, vx + vw, vy + vh];
        self.nodes
            .iter()
            .filter(|n| overlaps(n.bounds(), visible))
            .map(Node::instance)
            .collect()
    }
}

/// Half-open overlap on both axes. A node exactly at the right or bottom edge is
/// out, which keeps a node from being drawn by two adjacent tiles later.
fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Placement = Placement {
        origin: [0.0, 0.0],
        size: [100.0, 100.0],
        viewport: [100.0, 100.0],
        scale: 1.0,
        srgb_blend: false,
    };

    fn node(x: f32, y: f32) -> Node {
        Node {
            rect: [x, y, 10.0, 10.0],
            radii: [2.0; 4],
            angle: 0.0,
            fill: [1.0, 0.0, 0.0, 1.0],
            border_width: 1.0,
            border: [0.0, 0.0, 0.0, 1.0],
            clip: None,
            glyph: None,
        }
    }

    /// The claim D-005 and the seam both rest on. If this ever fails, the
    /// instance buffer is no longer Rune's and T1 is gone.
    #[test]
    fn the_instance_abi_is_still_128_bytes() {
        assert_eq!(core::mem::size_of::<Instance>(), 128);
    }

    #[test]
    fn a_node_fills_only_the_words_the_shader_reads() {
        let i = node(1.0, 2.0).instance();
        assert_eq!(i.rect, [1.0, 2.0, 10.0, 10.0]);
        assert_eq!(i.radii, [2.0; 4]);
        // Per-corner radii reach the GPU word unreordered: the shader's
        // quadrant select depends on this order, so a swap here would round
        // the wrong corner and nothing but a render would say so.
        let uneven = Node {
            radii: [1.0, 2.0, 3.0, 4.0],
            ..node(0.0, 0.0)
        };
        assert_eq!(uneven.instance().radii, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(i.params[0], 1.0, "border width");
        assert_eq!(i.uv, [0.0; 4], "uv is not ours yet");
        assert_eq!(
            i.fade, [0; 4],
            "never write a fade word we do not understand"
        );
    }

    /// The rotation rides in `params[2]`, which is shadow sigma in Rune's ABI
    /// and unused by both sides of ours. An unrotated node leaves it zero, so
    /// a buffer with no rotation in it is byte-identical to what it was.
    #[test]
    fn the_rotation_rides_in_the_shadow_sigma_word() {
        assert_eq!(node(0.0, 0.0).instance().params[2], 0.0);
        let turned = Node {
            angle: 0.5,
            ..node(0.0, 0.0)
        };
        assert_eq!(turned.instance().params[2], 0.5);
    }

    /// The clip word: all zeroes is the ABI's "no clip", and a clipped node
    /// writes its rectangle through unchanged.
    #[test]
    fn the_clip_word_is_zero_until_a_node_is_clipped() {
        assert_eq!(node(0.0, 0.0).instance().clip, [0.0; 4]);
        let clipped = Node {
            clip: Some([1.0, 2.0, 30.0, 40.0]),
            ..node(0.0, 0.0)
        };
        assert_eq!(clipped.instance().clip, [1.0, 2.0, 30.0, 40.0]);
    }

    #[test]
    fn culling_keeps_what_the_view_can_see() {
        let mut scene = Scene::new();
        scene.push(node(0.0, 0.0));
        scene.push(node(50.0, 50.0));
        scene.push(node(500.0, 500.0));

        let view = View::default();
        assert_eq!(
            scene.instances().len(),
            3,
            "the exact path draws everything"
        );
        assert_eq!(
            scene.visible_instances(&view, AT).len(),
            2,
            "the far node is offscreen"
        );
    }

    /// Panning must change *which* nodes are visible without changing the scene.
    #[test]
    fn panning_changes_the_visible_set_and_not_the_scene() {
        let mut scene = Scene::new();
        scene.push(node(0.0, 0.0));
        scene.push(node(500.0, 500.0));
        let before = scene.clone();

        let panned = View {
            pan: [495.0, 495.0],
            zoom: 1.0,
        };
        let visible = scene.visible_instances(&panned, AT);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].rect[0], 500.0, "the far node, now near");
        assert_eq!(scene, before, "culling must not mutate the scene");
    }

    /// A node touching the view's edge from outside is out, so two adjacent
    /// views never both claim it.
    #[test]
    fn the_overlap_test_is_half_open() {
        let mut scene = Scene::new();
        scene.push(Node {
            rect: [100.0, 0.0, 10.0, 10.0],
            ..node(0.0, 0.0)
        });
        assert_eq!(
            scene.visible_instances(&View::default(), AT).len(),
            0,
            "a node starting exactly at the right edge is out"
        );
    }

    /// Zero rotation must leave the bounds bit-identical to the rect, so an
    /// unrotated document culls exactly as it did before angles existed.
    #[test]
    fn an_unrotated_nodes_bounds_are_its_rect() {
        let n = node(3.0, 7.0);
        assert_eq!(n.bounds(), [3.0, 7.0, 13.0, 17.0]);
    }

    /// A rotated node's cull bounds are the AABB of its rotated corners.
    ///
    /// The regression this guards: a tall thin bar standing just off the
    /// view's right edge swings into view when it turns flat, and a cull that
    /// still used the unrotated rect would drop it while it is plainly
    /// visible.
    #[test]
    fn a_rotated_node_near_the_viewport_edge_is_not_dropped() {
        let bar = Node {
            // Centred at (110, 50): 4 wide, 40 tall, wholly right of the
            // 100-wide view while unrotated.
            rect: [108.0, 30.0, 4.0, 40.0],
            ..node(0.0, 0.0)
        };
        let mut flat = Scene::new();
        flat.push(bar);
        assert!(
            flat.visible_instances(&View::default(), AT).is_empty(),
            "unrotated, the bar is past the right edge",
        );

        let mut turned = Scene::new();
        turned.push(Node {
            angle: core::f32::consts::FRAC_PI_2,
            ..bar
        });
        assert_eq!(
            turned.visible_instances(&View::default(), AT).len(),
            1,
            "a quarter turn swings its ends into the view",
        );
    }

    #[test]
    fn an_empty_scene_emits_nothing() {
        let scene = Scene::new();
        assert!(scene.is_empty());
        assert!(scene.visible_instances(&View::default(), AT).is_empty());
    }
}

#[cfg(test)]
mod glyph_tests {
    use super::*;

    fn glyph_node() -> Node {
        Node {
            rect: [10.0, 20.0, 8.0, 12.0],
            radii: [0.0; 4],
            angle: 0.0,
            fill: [0.1, 0.1, 0.1, 1.0],
            border_width: 0.0,
            border: [0.0; 4],
            clip: None,
            glyph: Some([0.25, 0.5, 0.3, 0.6]),
        }
    }

    /// A glyph node carries the atlas rect and the glyph kind.
    ///
    /// **The kind is how the shader tells them apart**, and it comes from
    /// `rune_paint`'s constants rather than a number written here: a change on
    /// Rune's side should be a compile error, not glyphs quietly rendering as
    /// rectangles.
    #[test]
    fn a_glyph_instance_carries_its_atlas_rect_and_kind() {
        let i = glyph_node().instance();
        assert_eq!(i.uv, [0.25, 0.5, 0.3, 0.6], "the atlas rect rides in uv");
        assert_eq!(i.params[1], rune_paint::KIND_GLYPH, "and the kind says so");
    }

    /// A plain node is still a rect, and its uv stays zero.
    #[test]
    fn a_rect_instance_is_unchanged() {
        let i = Node {
            clip: None,
            glyph: None,
            ..glyph_node()
        }
        .instance();
        assert_eq!(i.uv, [0.0; 4]);
        assert_eq!(i.params[1], rune_paint::KIND_RECT);
    }

    /// The two kinds are actually different, which is the whole premise.
    #[test]
    fn the_two_kinds_differ() {
        assert_ne!(rune_paint::KIND_RECT, rune_paint::KIND_GLYPH);
    }
}
