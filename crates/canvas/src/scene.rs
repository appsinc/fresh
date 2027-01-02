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

use crate::blur::BlurJob;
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
/// | 1   | x: paint kind (0 solid, 1 linear, 2 radial, 3 conic, 4 image, 5 shader); y: angle in radians (linear direction or conic from); z: group opacity over the composite; w: bg-blend mode index | gradients, images, shaders |
/// | 2   | gradient stop 0 colour rgba (sRGB, straight); **kind 4**: the image's atlas rect u0, v0, u1, v1, written by the renderer at upload | gradients, images |
/// | 3   | gradient stop 1 colour rgba; **kind 4**: x fit mode, y and z position fractions, w tile flag | gradients, images |
/// | 4   | gradient stop 2 colour rgba; **kind 4**: x, y natural size in canvas units, written by the renderer at upload (zero until the key resolves, which paints the plain fill) | gradients, images |
/// | 5   | x, y, z: stop positions 0..1; w: stop count (0 means not a gradient) | gradients |
/// | 6   | x: 1.0 when this instance is a drop-shadow quad; y: sigma, z: pad (canvas units) | shadows |
/// | 7   | inner shadow 1: offset x, offset y, sigma, spread (canvas units) | shadows |
/// | 8   | inner shadow 1 colour rgba (sRGB; zero alpha means no layer) | shadows |
/// | 9   | inner shadow 2: offset x, offset y, sigma, spread | shadows |
/// | 10  | inner shadow 2 colour rgba | shadows |
/// | 11  | x: border style (0 solid, 1 dashed, 2 dotted); y: 1-based extra_index into `DrawList::extras` (0 = none); z: shader preset id (1..=12); w: reserved | strokes, shaders, photo |
///
/// Rows 6 to 11 were added for shadows: two rows cannot hold a drop-shadow
/// control word plus two inner layers (eight floats each), and squatting on
/// the gradient rows would collide with the work being built beside this.
/// Row 11 was the reserve, and the dash work took its x word.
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

/// The paint kind word for a live procedural GPU shader fill (`words[1].x`).
pub const KIND_SHADER: f32 = 5.0;

/// Live procedural GPU shader fill attached to a node (`crates/shaders`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShaderFill {
    /// Built-in preset id (`1..=12`, from `shaders::ShaderSpec::preset_gpu_id`).
    pub preset_id: u32,
    /// Packed 256-byte uniform parameters (`u_params[0..15]`).
    pub params: [[f32; 4]; 16],
}

/// Sparse 256-byte extra uniform record uploaded beside `PaintRec` (`@binding(5)`).
/// Used for shader fills (16 `vec4`s) and photo grades (first 12 `vec4`s).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ExtraRec {
    pub words: [[f32; 4]; 16],
}

impl Default for ExtraRec {
    fn default() -> Self {
        Self {
            words: [[0.0; 4]; 16],
        }
    }
}

/// One tessellated vector fill or stroke mesh rendered on the GPU.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshDraw {
    /// Canvas-space offset added to every vertex position.
    pub origin: [f32; 2],
    /// Tessellated vertices (`pos` in local path space, `uv` in `0..=1`).
    pub vertices: Vec<vector::Vertex>,
    /// Triangle indices (length multiple of 3).
    pub indices: Vec<u32>,
    /// Straight RGBA fill color (0..=1). Used when `shader` is `None`.
    pub fill: [f32; 4],
    /// Optional live GPU shader fill evaluated across vertex `uv`.
    pub shader: Option<ShaderFill>,
    /// Optional canvas-space scissor clip `[x0, y0, x1, y1]`.
    pub clip: Option<[f32; 4]>,
}

impl MeshDraw {
    /// Canvas-space AABB `[x0, y0, x1, y1]` for culling, or `None` when empty.
    #[must_use]
    pub fn bounds(&self) -> Option<[f32; 4]> {
        if self.vertices.is_empty() || self.indices.len() < 3 {
            return None;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for v in &self.vertices {
            let x = v.pos[0] + self.origin[0];
            let y = v.pos[1] + self.origin[1];
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        Some([min_x, min_y, max_x, max_y])
    }
}

/// GPU vertex format for the vector triangle mesh pass (64 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    /// `[extra_index_1based, preset_id, has_clip, 0.0]`
    pub meta: [f32; 4],
    /// `[x0, y0, x1, y1]` in canvas space when `meta[2] > 0.5`.
    pub clip: [f32; 4],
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
    /// Sparse extra uniform records for shader fills, photo grades, and vector
    /// mesh shaders, indexed 1-based. Empty for ordinary scenes.
    pub extras: Vec<ExtraRec>,
    pub runs: Vec<Run>,
    /// The blurred nodes' work orders, indexing into `instances`, in
    /// instance order (a node's backdrop job before its layer job). At most
    /// [`crate::blur::MAX_JOBS`]; nodes past the cap paint sharp, documented
    /// rather than silent.
    pub blurs: Vec<BlurJob>,
    /// The image-filled nodes, indexing into `instances`. The scene cannot
    /// know where an image sits in the atlas (or whether its bytes have
    /// arrived at all), so the renderer resolves each key at upload and
    /// writes the atlas rect and natural size into that row's paint record.
    pub images: Vec<ImageRef>,
    /// Packed vertices for tessellated vector meshes. Empty for ordinary scenes.
    pub mesh_vertices: Vec<MeshVertex>,
    /// Triangle indices into `mesh_vertices` (length multiple of 3).
    pub mesh_indices: Vec<u32>,
}

/// One instance that wants an image, by key. See [`DrawList::images`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageRef {
    /// Index of the instance (and its paint record) in the draw list.
    pub at: u32,
    pub key: crate::images::ImageKey,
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
    /// A gradient painted over the fill, the way CSS layers a
    /// `background-image` over its `background-color`. `None` is a plain
    /// solid fill, and writes nothing to the paint record, so a scene with
    /// no gradients stays byte-identical to what it was.
    pub gradient: Option<crate::gradient::Gradient>,
    /// An image painted over the fill, the other thing a CSS
    /// `background-image` can be. The subset carries one background-image
    /// layer, so when both this and `gradient` are set the image wins; the
    /// flatten should not produce that state. Until the key's bytes are
    /// uploaded the node draws its plain fill: the loading state is the
    /// fill, documented rather than a hole.
    pub image: Option<crate::images::ImageFill>,
    /// Mirror the node's content about its own centre, x then y: the
    /// `-scale-x-100` / `-scale-y-100` flips. Pure geometry: the shader
    /// negates the local coordinate, so fills, gradients, images, radii and
    /// per-side borders all mirror together, exactly what CSS `scale(-1)`
    /// does. The quad itself does not move; a centre-flip of an
    /// axis-aligned rect is the same rect.
    pub flip: [bool; 2],
    /// Border widths in canvas units: top, right, bottom, left, CSS order.
    /// All zero draws no border; four equal values are the uniform case.
    pub border_widths: [f32; 4],
    pub border: [f32; 4],
    /// How the border's line is drawn: solid (the default, and the zero
    /// paint word, so every existing scene is byte-identical), or Chrome's
    /// measured dash and square-dot patterns (`crate::dash` owns the
    /// numbers and the corner cut).
    pub stroke_style: crate::dash::StrokeStyle,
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
    /// A layer blur (CSS `filter: blur()`): the Gaussian standard deviation
    /// in canvas units — **CSS's own parameter, unhalved**, unlike a
    /// box-shadow's blur radius (`crate::blur`'s module docs own the
    /// convention and the honest cuts). `None` is no blur, which is almost
    /// every node and costs nothing: no job, no passes, byte-identical
    /// instance and paint words.
    pub blur: Option<f32>,
    /// A backdrop blur (CSS `backdrop-filter: blur()`), same convention:
    /// what was painted beneath this node is blurred and masked to the
    /// node's rounded box before the node's own fill paints over it.
    pub backdrop_blur: Option<f32>,
    /// Optional live procedural GPU shader fill (`crates/shaders`).
    pub shader: Option<ShaderFill>,
    /// Optional non-destructive GPU photo grade uniforms (`crates/photo`),
    /// applied when this node draws an image fill.
    pub photo_grade: Option<[[f32; 4]; 12]>,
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
            gradient: None,
            image: None,
            flip: [false; 2],
            shadow: Shadow::None,
            blur: None,
            backdrop_blur: None,
            stroke_style: crate::dash::StrokeStyle::Solid,
            shader: None,
            photo_grade: None,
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
        // A layer blur spills past the box by three sigma, and a cull that
        // used the box would drop a node whose falloff is plainly on screen.
        // A backdrop blur adds nothing: its patch is masked to the box.
        let pad = self.blur.map_or(0.0, crate::blur::pad);
        [cx - ex - pad, cy - ey - pad, cx + ex + pad, cy + ey + pad]
    }

    /// This node's paint record, row-for-row beside [`Node::instance`].
    #[must_use]
    pub fn paint_rec(&self) -> PaintRec {
        let mut rec = PaintRec::default();
        rec.words[0] = self.border_widths;
        rec.words[11][0] = self.stroke_style.index();
        // One background-image layer, and the image is it: rows 2 to 5 are
        // shared between the two kinds, so writing both would hand the
        // image's fit words to the gradient reader.
        if let Some(image) = &self.image {
            image.write(&mut rec);
        } else if let Some(gradient) = &self.gradient {
            gradient.write(&mut rec);
        }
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
                // **`params[3]` is Rune's glyph coverage exponent** and the
                // flip bits in ours (x is bit 1, y is bit 2), under the
                // same bargain as the angle above: our shader never reads
                // an exponent and our scene never writes one. An unflipped
                // node writes the zero this word has always been.
                f32::from(u8::from(self.flip[0])) + 2.0 * f32::from(u8::from(self.flip[1])),
            ],
            uv: self.glyph.unwrap_or([0.0; 4]),
            clip: self.clip.unwrap_or([0.0; 4]),
            fade: [0; 4],
        }
    }
}

/// The canvas's nodes and tessellated vector meshes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    nodes: Vec<Node>,
    meshes: Vec<MeshDraw>,
}

impl Scene {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            nodes: Vec::new(),
            meshes: Vec::new(),
        }
    }

    pub fn push(&mut self, node: Node) {
        self.nodes.push(node);
    }

    pub fn push_mesh(&mut self, mesh: MeshDraw) {
        self.meshes.push(mesh);
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.meshes.is_empty()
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

    /// The tessellated vector meshes, for reading.
    #[must_use]
    pub fn meshes(&self) -> &[MeshDraw] {
        &self.meshes
    }

    /// Every node as an instance, unculled. The exact path.
    #[must_use]
    pub fn instances(&self) -> Vec<Instance> {
        self.nodes.iter().map(Node::instance).collect()
    }

    /// Every node and vector mesh ready for upload, unculled. The exact path.
    #[must_use]
    pub fn draw_list(&self) -> DrawList {
        list(self.nodes.iter(), self.meshes.iter())
    }

    /// [`Scene::visible_instances`], with the blend runs and visible vector
    /// meshes the draw needs.
    #[must_use]
    pub fn visible_draw_list(&self, view: &View, at: Placement) -> DrawList {
        let [vx, vy, vw, vh] = view.visible(at);
        let visible = [vx, vy, vx + vw, vy + vh];
        list(
            self.nodes.iter().filter(|n| overlaps(n.bounds(), visible)),
            self.meshes
                .iter()
                .filter(|m| m.bounds().is_some_and(|b| overlaps(b, visible))),
        )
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
fn list<'a>(
    nodes: impl Iterator<Item = &'a Node>,
    meshes: impl Iterator<Item = &'a MeshDraw>,
) -> DrawList {
    let mut out = DrawList::default();
    for node in nodes {
        out.instances.push(node.instance());
        let mut rec = node.paint_rec();
        let at = out.instances.len() as u32 - 1;
        // Sparse extra uniform records: shader fills take kind 5 and store
        // their 16-vec4 block; graded image fills keep kind 4 and store their
        // 12-vec4 grade in the first 12 slots. Ordinary nodes push nothing.
        if let Some(sf) = node.shader
            && sf.preset_id > 0
        {
            out.extras.push(ExtraRec { words: sf.params });
            rec.words[1] = [KIND_SHADER, 0.0, 1.0, 0.0];
            rec.words[11][1] = out.extras.len() as f32;
            rec.words[11][2] = sf.preset_id as f32;
        } else if let Some(image) = &node.image {
            // The image refs, indexing this very list for the same reason the
            // blur jobs do: a culled scene's refs point at the culled positions.
            out.images.push(ImageRef { at, key: image.key });
            if let Some(grade_words) = node.photo_grade {
                let mut words = [[0.0; 4]; 16];
                words[..12].copy_from_slice(&grade_words);
                out.extras.push(ExtraRec { words });
                rec.words[11][1] = out.extras.len() as f32;
            }
        }
        out.paint.push(rec);
        // The blur jobs, indexing this very list, so a culled scene's jobs
        // point at the culled positions. Backdrop before layer: the patch
        // beneath the node has to land before whatever replaces the node's
        // own draw. The cap is documented on `DrawList::blurs`.
        for (sigma, backdrop) in [(node.backdrop_blur, true), (node.blur, false)] {
            let Some(sigma) = sigma else { continue };
            if out.blurs.len() < crate::blur::MAX_JOBS {
                out.blurs.push(BlurJob::of(
                    at, sigma, backdrop, node.rect, node.radii, node.angle, node.clip,
                ));
            }
        }
        match out.runs.last_mut() {
            Some(run) if run.blend == node.blend => run.count += 1,
            _ => out.runs.push(Run {
                blend: node.blend,
                start: at,
                count: 1,
            }),
        }
    }
    for mesh in meshes {
        if mesh.vertices.is_empty() || mesh.indices.len() < 3 {
            continue;
        }
        let (extra_idx, preset_id) = match mesh.shader {
            Some(sf) if sf.preset_id > 0 => {
                out.extras.push(ExtraRec { words: sf.params });
                (out.extras.len() as f32, sf.preset_id as f32)
            }
            _ => (0.0, 0.0),
        };
        let (has_clip, clip) = match mesh.clip {
            Some(c) => (1.0, c),
            None => (0.0, [0.0; 4]),
        };
        let base = out.mesh_vertices.len() as u32;
        let vert_len = mesh.vertices.len() as u32;
        out.mesh_vertices
            .extend(mesh.vertices.iter().map(|v| MeshVertex {
                pos: [v.pos[0] + mesh.origin[0], v.pos[1] + mesh.origin[1]],
                uv: v.uv,
                color: mesh.fill,
                meta: [extra_idx, preset_id, has_clip, 0.0],
                clip,
            }));
        for tri in mesh.indices.as_chunks::<3>().0 {
            if tri[0] < vert_len && tri[1] < vert_len && tri[2] < vert_len {
                out.mesh_indices.push(base + tri[0]);
                out.mesh_indices.push(base + tri[1]);
                out.mesh_indices.push(base + tri[2]);
            }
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
#[path = "scene_tests.rs"]
mod tests;
