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

use crate::shadow::{InnerShadow, Shadow};
use crate::view::{Placement, View};

/// How a node composites over what is already painted beneath it.
///
/// **Only the modes a fixed-function blend unit can express.** The pass draws
/// front-to-back into one target and never reads the destination back, so the
/// CSS modes that need `B(Cb, Cs)` with both colours in hand (overlay, darken,
/// the HSL family) cannot be rendered here. They resolve to [`Blend::Normal`]
/// upstream rather than to an approximation: a wrong blend is a design
/// decision made for the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Blend {
    /// Source-over, CSS `normal`. The absence of a `mix-blend-*` class.
    #[default]
    Normal,
    /// CSS `multiply`: the result darkens, white is the identity.
    Multiply,
    /// CSS `screen`: the result lightens, black is the identity.
    Screen,
    /// CSS `plus-lighter`: a clamped channel sum (Porter-Duff "plus").
    Plus,
}

/// One consecutive stretch of instances sharing a blend mode.
///
/// **Document order is paint order**, so instances are never sorted by blend;
/// they are split into runs and the renderer switches pipelines between them.
/// An all-normal scene is exactly one run, which keeps it one draw call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub blend: Blend,
    /// Index of the run's first instance in the draw list.
    pub start: u32,
    /// How many instances the run covers.
    pub count: u32,
}

/// Per-instance paint words, in a storage buffer beside the 128-byte ABI.
///
/// **This is T3's "own primitive format" door opening** (0005): the ABI has
/// no room for per-side border widths, gradient stops or shadow geometry,
/// so they ride in a parallel record the fragment stage indexes by
/// `instance_index`. The ABI instance stays untouched, which keeps the
/// Rune-pipeline door open for everything the ABI can express.
///
/// Layout, one vec4 per row. A row a feature does not use stays zero, and a
/// zero record must always mean "what the ABI alone would have drawn":
///
/// | row | words | owner |
/// |-----|-------|-------|
/// | 0   | border widths top, right, bottom, left (canvas units) | strokes |
/// | 1   | x: paint kind (0 solid, 1 linear, 2 radial, 3 conic); yzw: geometry (angle or centre and radius, in unit space) | gradients |
/// | 2   | gradient stop 0 colour rgba (sRGB) | gradients |
/// | 3   | gradient stop 1 colour rgba | gradients |
/// | 4   | gradient stop 2 colour rgba | gradients |
/// | 5   | x, y, z: stop positions 0..1; w: stop count (0 means not a gradient) | gradients |
/// | 6   | x: 1.0 when this instance is a drop-shadow quad; y: sigma, z: pad (canvas units) | shadows |
/// | 7   | inner shadow 1: offset x, offset y, sigma, spread (canvas units) | shadows |
/// | 8   | inner shadow 1 colour rgba (sRGB; zero alpha means no layer) | shadows |
/// | 9   | inner shadow 2: offset x, offset y, sigma, spread | shadows |
/// | 10  | inner shadow 2 colour rgba | shadows |
/// | 11  | reserved | nobody |
///
/// Rows 6 to 11 were added for shadows: two rows cannot hold a drop-shadow
/// control word plus two inner layers (eight floats each), and squatting on
/// the gradient rows would collide with the work being built beside this.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PaintRec {
    pub words: [[f32; 4]; 12],
}

impl Default for PaintRec {
    fn default() -> Self {
        Self {
            words: [[0.0; 4]; 12],
        }
    }
}

/// Instances ready to upload, with the blend runs that partition them.
///
/// One type rather than a pair of slices, because the three only mean
/// anything together: runs index into exactly this instance list, the paint
/// records sit row-for-row beside it, and handing the renderer one without
/// the others is how an index goes stale.
#[derive(Debug, Clone, Default)]
pub struct DrawList {
    pub instances: Vec<Instance>,
    pub paint: Vec<PaintRec>,
    pub runs: Vec<Run>,
}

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
    /// Border widths in canvas units: top, right, bottom, left, CSS order.
    /// All zero draws no border; four equal values are the uniform case.
    pub border_widths: [f32; 4],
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
    /// How this node composites over what is beneath it. Not part of the
    /// 128-byte instance ABI: the blend unit is pipeline state, so it rides
    /// beside the instances as [`Run`]s rather than inside them.
    pub blend: Blend,
    /// This node's part in the shadow work: a drop-shadow quad, inner
    /// shadows on its own fragment, or (almost always) [`Shadow::None`].
    /// Rides the paint record, rows 6 to 10, never the 128-byte ABI.
    pub shadow: Shadow,
}

impl Default for Node {
    /// The zero node: an invisible, unrotated, unclipped rect. What a struct
    /// literal fills the fields it does not care about with.
    fn default() -> Self {
        Self {
            rect: [0.0; 4],
            radii: [0.0; 4],
            angle: 0.0,
            fill: [0.0; 4],
            border_widths: [0.0; 4],
            border: [0.0; 4],
            clip: None,
            glyph: None,
            blend: Blend::Normal,
            shadow: Shadow::None,
        }
    }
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

    /// This node's paint record, row-for-row beside [`Node::instance`].
    #[must_use]
    pub fn paint_rec(&self) -> PaintRec {
        let mut rec = PaintRec::default();
        rec.words[0] = self.border_widths;
        match self.shadow {
            Shadow::None => {}
            Shadow::Quad { sigma, pad } => {
                rec.words[6] = [1.0, sigma, pad, 0.0];
            }
            Shadow::Inner(layers) => {
                for (at, layer) in layers.iter().enumerate() {
                    let InnerShadow {
                        offset,
                        sigma,
                        spread,
                        colour,
                    } = *layer;
                    rec.words[7 + at * 2] = [offset[0], offset[1], sigma, spread];
                    rec.words[8 + at * 2] = colour;
                }
            }
        }
        rec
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
                // The ABI's single width word carries the widest side, for
                // the Rune-pipeline door; our shader reads the per-side
                // truth from the paint record instead.
                self.border_widths[0]
                    .max(self.border_widths[1])
                    .max(self.border_widths[2])
                    .max(self.border_widths[3]),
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

    /// Every node as an instance with its blend runs, unculled. The exact path.
    #[must_use]
    pub fn draw_list(&self) -> DrawList {
        list(self.nodes.iter())
    }

    /// [`Scene::visible_instances`], with the blend runs the draw needs.
    #[must_use]
    pub fn visible_draw_list(&self, view: &View, at: Placement) -> DrawList {
        let [vx, vy, vw, vh] = view.visible(at);
        let visible = [vx, vy, vx + vw, vy + vh];
        list(self.nodes.iter().filter(|n| overlaps(n.bounds(), visible)))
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

/// Instances and runs from one pass over the nodes, **in document order**.
///
/// A run extends while the blend holds and a new one opens where it changes:
/// never a sort, because paint order is document order and reordering by
/// blend would put a multiplied node under the sibling it is meant to sit on.
fn list<'a>(nodes: impl Iterator<Item = &'a Node>) -> DrawList {
    let mut out = DrawList::default();
    for node in nodes {
        out.instances.push(node.instance());
        out.paint.push(node.paint_rec());
        match out.runs.last_mut() {
            Some(run) if run.blend == node.blend => run.count += 1,
            _ => out.runs.push(Run {
                blend: node.blend,
                start: out.instances.len() as u32 - 1,
                count: 1,
            }),
        }
    }
    out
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
            border_widths: [1.0; 4],
            border: [0.0, 0.0, 0.0, 1.0],
            clip: None,
            glyph: None,
            blend: Blend::Normal,
            shadow: Shadow::None,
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

    /// The shadow words ride rows 6 to 10 of the paint record, and a node
    /// with no shadow leaves them zero: byte-identical paint words are what
    /// keeps every existing scene drawing exactly what it drew.
    #[test]
    fn shadow_words_ride_rows_six_to_ten() {
        let plain = node(0.0, 0.0).paint_rec();
        for (row, words) in plain.words.iter().enumerate().skip(6) {
            assert_eq!(*words, [0.0; 4], "row {row} must stay zero");
        }
        let quad = Node {
            shadow: Shadow::Quad {
                sigma: 2.0,
                pad: 6.0,
            },
            ..node(0.0, 0.0)
        };
        assert_eq!(quad.paint_rec().words[6], [1.0, 2.0, 6.0, 0.0]);
        let inner = Node {
            shadow: Shadow::Inner([
                InnerShadow {
                    offset: [1.0, 2.0],
                    sigma: 3.0,
                    spread: 4.0,
                    colour: [0.1, 0.2, 0.3, 0.4],
                },
                InnerShadow::NONE,
            ]),
            ..node(0.0, 0.0)
        };
        let rec = inner.paint_rec();
        assert_eq!(rec.words[7], [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(rec.words[8], [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(rec.words[9], [0.0; 4], "one layer leaves the second zero");
        assert_eq!(rec.words[10], [0.0; 4]);
    }

    #[test]
    fn an_empty_scene_emits_nothing() {
        let scene = Scene::new();
        assert!(scene.is_empty());
        assert!(scene.visible_instances(&View::default(), AT).is_empty());
        let list = scene.draw_list();
        assert!(list.instances.is_empty() && list.runs.is_empty());
    }

    /// The common case must stay one draw call: a scene with no `mix-blend-*`
    /// in it is one run, exactly as it drew before blends existed.
    #[test]
    fn an_all_normal_scene_is_one_run() {
        let mut scene = Scene::new();
        for i in 0..5 {
            scene.push(node(i as f32 * 12.0, 0.0));
        }
        let list = scene.draw_list();
        assert_eq!(list.instances.len(), 5);
        assert_eq!(
            list.runs,
            [Run {
                blend: Blend::Normal,
                start: 0,
                count: 5,
            }],
            "no blend in the scene means no extra draw calls"
        );
    }

    /// Runs split where the blend changes and nowhere else, **in document
    /// order**: a sort by blend would be fewer pipeline switches and the wrong
    /// picture, because paint order is document order.
    #[test]
    fn alternating_blends_split_into_ordered_runs() {
        let blends = [
            Blend::Normal,
            Blend::Multiply,
            Blend::Multiply,
            Blend::Screen,
            Blend::Normal,
            Blend::Plus,
        ];
        let mut scene = Scene::new();
        for (i, blend) in blends.into_iter().enumerate() {
            scene.push(Node {
                blend,
                ..node(i as f32 * 12.0, 0.0)
            });
        }
        let list = scene.draw_list();
        assert_eq!(list.instances.len(), 6, "every node is still drawn");
        assert_eq!(
            list.runs,
            [
                Run {
                    blend: Blend::Normal,
                    start: 0,
                    count: 1,
                },
                Run {
                    blend: Blend::Multiply,
                    start: 1,
                    count: 2,
                },
                Run {
                    blend: Blend::Screen,
                    start: 3,
                    count: 1,
                },
                Run {
                    blend: Blend::Normal,
                    start: 4,
                    count: 1,
                },
                Run {
                    blend: Blend::Plus,
                    start: 5,
                    count: 1,
                },
            ],
        );
        // The runs tile the instance list with no gap and no overlap, so a
        // draw that walks them draws everything exactly once.
        let mut next = 0;
        for run in &list.runs {
            assert_eq!(run.start, next);
            next += run.count;
        }
        assert_eq!(next as usize, list.instances.len());
        // And the instances kept document order: the x positions ascend.
        for (i, instance) in list.instances.iter().enumerate() {
            assert_eq!(instance.rect[0], i as f32 * 12.0);
        }
    }

    /// Culling a run's middle out must not fuse what is left into a wrong run:
    /// the visible list is rebuilt from the visible nodes alone.
    #[test]
    fn the_visible_list_splits_runs_over_what_survives_the_cull() {
        let mut scene = Scene::new();
        scene.push(Node {
            blend: Blend::Multiply,
            ..node(0.0, 0.0)
        });
        // Offscreen, so the two multiply nodes around it become one run.
        scene.push(Node {
            blend: Blend::Screen,
            ..node(500.0, 500.0)
        });
        scene.push(Node {
            blend: Blend::Multiply,
            ..node(50.0, 50.0)
        });
        let list = scene.visible_draw_list(&View::default(), AT);
        assert_eq!(list.instances.len(), 2);
        assert_eq!(
            list.runs,
            [Run {
                blend: Blend::Multiply,
                start: 0,
                count: 2,
            }],
            "the culled screen node must not leave a seam in the runs"
        );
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
            border_widths: [0.0; 4],
            border: [0.0; 4],
            clip: None,
            glyph: Some([0.25, 0.5, 0.3, 0.6]),
            blend: Blend::Normal,
            shadow: Shadow::None,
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
