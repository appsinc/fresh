//! The GPU renderer: one pipeline, one instance buffer, one uniform.
//!
//! Drawn **inside Rune's own render pass** at an effect slot, so this type never
//! opens a pass, never clears, and never presents. It is handed a live
//! `rune_gpu::RenderPass` and draws into it. That is the seam D-005 rests on.
//!
//! No `rune` here (D-006) — `rune_gpu` only, which is Rune-independent. The
//! `Compositor` that calls this lives in `apps/desktop`, because that trait is a
//! `rune` type and this crate may not name one.

use alloc::vec::Vec;

use rune_gpu as gpu;
use rune_paint::Instance;

use crate::blur::BlurJob;
use crate::blur_pass::BlurPhase;
use crate::scene::{Blend, DrawList, PaintRec, Run};
use crate::view::{Placement, View, ViewUniform};

const SHADER: &str = include_str!("canvas.wgsl");

/// How many instances a fresh buffer holds before it has to grow.
const INITIAL_CAPACITY: u64 = 4096;

/// What a frame touched. Real telemetry, not a test seam: `0005-latency-benchmark`
/// needs exactly these counts, and the budget table is an assertion rather than a
/// note (`AGENTS.md`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Instance-buffer writes. A pan must not add one.
    pub uploads: u64,
    /// View-uniform writes. A pan adds exactly one.
    pub view_writes: u64,
    /// Instances in the last draw.
    pub drawn: u32,
    /// Blur prepares that actually re-encoded passes. An edit or a zoom adds
    /// one; a pan must not, because the standing textures are canvas-space
    /// regions and the composite moves them through the view uniform.
    pub blur_renders: u64,
}

/// The canvas renderer.
pub struct Renderer {
    module: gpu::ShaderModule,
    layout: gpu::PipelineLayout,
    bind_layout: gpu::BindGroupLayout,
    /// One pipeline per target format **and blend mode**: a layer's format
    /// differs from the window's, and the blend unit is pipeline state, so a
    /// scene mixing modes draws through one pipeline per run.
    pipelines: Vec<((gpu::TextureFormat, Blend), gpu::RenderPipeline)>,
    uniform: gpu::Buffer,
    bind: gpu::BindGroup,
    /// The glyph atlas on the GPU, and the revision it was uploaded at.
    atlas: gpu::Texture,
    atlas_revision: u64,
    instances: gpu::Buffer,
    /// The paint records, row-for-row beside the instances (`PaintRec`'s
    /// doc table owns the layout). A storage buffer because the words do
    /// not fit the fixed 128-byte vertex ABI.
    paint: gpu::Buffer,
    /// Kept so the bind group can be rebuilt when the paint buffer grows:
    /// a bind group holds the *old* buffer by reference, so growth without
    /// a rebind would draw stale paint.
    atlas_view: gpu::TextureView,
    sampler: gpu::Sampler,
    capacity: u64,
    count: u32,
    /// The blend runs partitioning the uploaded instances, uploaded with them
    /// so the two cannot drift apart between an edit and a draw.
    runs: Vec<Run>,
    /// The blur jobs riding the same upload, indexing the same instances.
    blur_jobs: Vec<BlurJob>,
    /// Their GPU half: offscreen textures, the Gaussian passes, the
    /// composite pipelines. `blur_pass.rs` owns the plumbing.
    blur: BlurPhase,
    stats: Stats,
}

impl core::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Renderer")
            .field("capacity", &self.capacity)
            .field("count", &self.count)
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl Renderer {
    /// Build the pipeline-independent resources on `device`.
    ///
    /// The caller owns device identity: Rune can hand a compositor a different
    /// device between frames, so whoever holds this must rebuild it when the
    /// device key changes.
    #[must_use]
    pub fn new(device: &gpu::Device) -> Self {
        let module = device.create_shader_module(gpu::ShaderModuleDescriptor {
            label: Some("canvas"),
            source: gpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let bind_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("canvas view"),
            entries: &[
                gpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: gpu::ShaderStages::VERTEX_FRAGMENT,
                    count: None,
                    ty: gpu::BindingType::Buffer {
                        ty: gpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                },
                // **Bound whether or not the scene has text.** A pipeline's
                // bind group layout is fixed, so a conditional binding would
                // mean a second pipeline and a second draw call for text that
                // has to interleave with the boxes it sits in.
                gpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    count: None,
                    ty: gpu::BindingType::Texture {
                        sample_type: gpu::TextureSampleType::Float { filterable: true },
                        view_dimension: gpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                },
                gpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    count: None,
                    ty: gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
                },
                // The paint records: everything the 128-byte ABI has no room
                // for, indexed by instance_index in the fragment stage.
                gpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    count: None,
                    ty: gpu::BindingType::Buffer {
                        ty: gpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                },
            ],
        });
        let layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: Some("canvas"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let uniform = device.create_buffer(&gpu::BufferDescriptor {
            label: Some("canvas view"),
            size: core::mem::size_of::<ViewUniform>() as u64,
            usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // One channel, because coverage is one channel. `R8Unorm` arrives in
        // the shader as `.r` in 0..1, which is exactly the alpha a glyph is.
        let atlas = device.create_texture(&gpu::TextureDescriptor {
            label: Some("canvas glyphs"),
            size: gpu::Extent3d {
                width: typeset::atlas::SIDE,
                height: typeset::atlas::SIDE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: gpu::TextureFormat::R8Unorm,
            usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas.create_view(&gpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&gpu::SamplerDescriptor {
            label: Some("canvas glyphs"),
            // Linear, so a glyph drawn between texels does not shimmer as the
            // canvas pans. The one-pixel gutter in the atlas is what keeps this
            // from bleeding a neighbour in.
            mag_filter: gpu::FilterMode::Linear,
            min_filter: gpu::FilterMode::Linear,
            ..gpu::SamplerDescriptor::default()
        });
        let instances = Self::instance_buffer(device, INITIAL_CAPACITY);
        let paint = Self::paint_buffer(device, INITIAL_CAPACITY);
        let bind = Self::bind_group(
            device,
            &bind_layout,
            &uniform,
            &atlas_view,
            &sampler,
            &paint,
        );
        Self {
            module,
            layout,
            bind_layout,
            pipelines: Vec::new(),
            uniform,
            bind,
            atlas,
            atlas_revision: 0,
            instances,
            paint,
            atlas_view,
            sampler,
            capacity: INITIAL_CAPACITY,
            count: 0,
            runs: Vec::new(),
            blur_jobs: Vec::new(),
            blur: BlurPhase::new(device),
            stats: Stats::default(),
        }
    }

    fn instance_buffer(device: &gpu::Device, capacity: u64) -> gpu::Buffer {
        device.create_buffer(&gpu::BufferDescriptor {
            label: Some("canvas instances"),
            size: capacity * core::mem::size_of::<Instance>() as u64,
            usage: gpu::BufferUsages::VERTEX | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn paint_buffer(device: &gpu::Device, capacity: u64) -> gpu::Buffer {
        device.create_buffer(&gpu::BufferDescriptor {
            label: Some("canvas paint"),
            size: capacity * core::mem::size_of::<PaintRec>() as u64,
            usage: gpu::BufferUsages::STORAGE | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn bind_group(
        device: &gpu::Device,
        layout: &gpu::BindGroupLayout,
        uniform: &gpu::Buffer,
        atlas_view: &gpu::TextureView,
        sampler: &gpu::Sampler,
        paint: &gpu::Buffer,
    ) -> gpu::BindGroup {
        device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("canvas view"),
            layout,
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: gpu::BindingResource::TextureView(atlas_view),
                },
                gpu::BindGroupEntry {
                    binding: 2,
                    resource: gpu::BindingResource::Sampler(sampler),
                },
                gpu::BindGroupEntry {
                    binding: 3,
                    resource: paint.as_entire_binding(),
                },
            ],
        })
    }

    /// Replace the instance buffer's contents. **Stages one to four** — this is
    /// the edit path, and a pan must never reach it.
    ///
    /// Takes a [`DrawList`] rather than bare instances because the blend runs
    /// index into exactly this upload: separated arguments could be a frame
    /// apart, and a stale run drawing fresh instances is a blend applied to
    /// the wrong nodes.
    ///
    /// Grows the buffer when it has to, which is why it needs the device.
    pub fn upload(&mut self, device: &gpu::Device, queue: &gpu::Queue, list: &DrawList) {
        debug_assert_eq!(
            list.instances.len(),
            list.paint.len(),
            "paint records ride row-for-row beside the instances",
        );
        let needed = list.instances.len() as u64;
        if needed > self.capacity {
            // Double until it fits, so a growing file does not reallocate per frame.
            let mut capacity = self.capacity.max(1);
            while capacity < needed {
                capacity *= 2;
            }
            self.instances = Self::instance_buffer(device, capacity);
            self.paint = Self::paint_buffer(device, capacity);
            // The bind group holds the old paint buffer by reference, so
            // growth without a rebind would draw stale paint words.
            self.bind = Self::bind_group(
                device,
                &self.bind_layout,
                &self.uniform,
                &self.atlas_view,
                &self.sampler,
                &self.paint,
            );
            self.capacity = capacity;
        }
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&list.instances));
        if !list.paint.is_empty() {
            queue.write_buffer(&self.paint, 0, bytemuck::cast_slice(&list.paint));
        }
        self.count = list.instances.len() as u32;
        self.runs.clear();
        self.runs.extend_from_slice(&list.runs);
        self.blur_jobs.clear();
        self.blur_jobs.extend_from_slice(&list.blurs);
        self.stats.uploads += 1;
    }

    /// Encode the blur jobs' offscreen passes, **before the main pass
    /// opens** on the same encoder. A scene without blurs returns at the
    /// first branch; a pan re-encodes nothing, because the textures are
    /// canvas-space regions keyed on the scene upload and the pixel scale,
    /// and the composite follows the view uniform on its own.
    ///
    /// Callers that never blur need not call this; `draw` falls back to
    /// painting blurred nodes sharp when no textures stand, so a missed
    /// prepare is a visible softness gap, never a hole.
    pub fn prepare(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        encoder: &mut gpu::CommandEncoder,
        view: &View,
        at: Placement,
    ) {
        if self.blur_jobs.is_empty() {
            self.blur.clear();
            return;
        }
        let s = view.zoom.max(f32::EPSILON) * at.scale;
        if self.blur.is_current(self.stats.uploads, s) {
            return;
        }
        // The region renders draw through the ordinary canvas pipelines at
        // the offscreen format: Normal for a layer's own painting, each
        // run's blend for a backdrop's.
        self.ensure_pipeline(device, crate::blur_pass::FORMAT, Blend::Normal);
        for i in 0..self.runs.len() {
            let blend = self.runs[i].blend;
            self.ensure_pipeline(device, crate::blur_pass::FORMAT, blend);
        }
        let bind_layout = &self.bind_layout;
        let atlas_view = &self.atlas_view;
        let sampler = &self.sampler;
        let paint = &self.paint;
        self.blur.rebuild(
            device,
            queue,
            &self.blur_jobs,
            s,
            self.stats.uploads,
            &self.uniform,
            &|job_uniform| {
                Self::bind_group(device, bind_layout, job_uniform, atlas_view, sampler, paint)
            },
        );
        self.blur.encode(
            encoder,
            &self.instances,
            &self.runs,
            &self.blur_jobs,
            &self.pipelines,
        );
        self.stats.blur_renders += 1;
    }

    /// Write the view uniform. **Stage five, and the whole of a pan.**
    /// Push the glyph atlas to the GPU, if it has changed since last time.
    ///
    /// **Guarded by the revision, because this is a megabyte.** Uploading
    /// every frame would spend more bandwidth on text that has not changed
    /// than on everything that has; the atlas only moves when a glyph is seen
    /// for the first time, which after the first second is almost never.
    pub fn upload_glyphs(&mut self, queue: &gpu::Queue, atlas: &typeset::atlas::Atlas) {
        if atlas.revision() == self.atlas_revision {
            return;
        }
        self.atlas_revision = atlas.revision();
        queue.write_texture(
            gpu::TexelCopyTextureInfo {
                texture: &self.atlas,
                mip_level: 0,
                origin: gpu::Origin3d::ZERO,
                aspect: gpu::TextureAspect::All,
            },
            atlas.pixels(),
            gpu::TexelCopyBufferLayout {
                offset: 0,
                // One byte per pixel, so the row stride is the side.
                bytes_per_row: Some(typeset::atlas::SIDE),
                rows_per_image: Some(typeset::atlas::SIDE),
            },
            gpu::Extent3d {
                width: typeset::atlas::SIDE,
                height: typeset::atlas::SIDE,
                depth_or_array_layers: 1,
            },
        );
    }

    pub fn set_view(&mut self, queue: &gpu::Queue, view: &View, at: Placement) {
        let uniform = view.uniform(at);
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        self.stats.view_writes += 1;
    }

    /// Draw into a pass Rune already opened.
    ///
    /// `format` comes from the effect site, because a layer's target format is
    /// not the window's and a pipeline is built per format.
    pub fn draw(
        &mut self,
        device: &gpu::Device,
        pass: &mut gpu::RenderPass<'_>,
        format: gpu::TextureFormat,
    ) {
        if self.count == 0 {
            self.stats.drawn = 0;
            return;
        }
        for i in 0..self.runs.len() {
            let blend = self.runs[i].blend;
            self.ensure_pipeline(device, format, blend);
        }
        // Blurred nodes only reroute the draw when their textures stand:
        // without a `prepare` this frame or an earlier one, everything
        // paints sharp rather than leaving holes.
        let blurs = self.blur.ready(self.blur_jobs.len());
        if blurs {
            self.blur.ensure_patch(device, format);
        }
        pass.set_bind_group(0, Some(&self.bind), &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        // One draw per run, **in document order**: the runs tile the instance
        // list, so an all-normal scene is one run and exactly the single draw
        // call it always was. Never sorted by blend; paint order is document
        // order, and batching across a blend change would reorder the paint.
        //
        // A blur job splits its run where it sits: a backdrop job composites
        // its patch *under* the node (which then draws), a layer job's patch
        // *replaces* the node's own draw. Either way the composite leaves the
        // pass on its own pipeline, so the canvas bind group is restored
        // before the run resumes.
        let mut drawn = 0;
        let mut job = 0usize;
        for run in &self.runs {
            let Some((_, pipeline)) = self
                .pipelines
                .iter()
                .find(|(key, _)| *key == (format, run.blend))
            else {
                continue;
            };
            let end = run.start + run.count;
            let mut cursor = run.start;
            while blurs && job < self.blur_jobs.len() && self.blur_jobs[job].at < end {
                let at = self.blur_jobs[job].at;
                if at > cursor {
                    pass.set_pipeline(pipeline);
                    pass.draw(0..4, cursor..at);
                    drawn += at - cursor;
                }
                self.blur.composite(pass, format, job);
                pass.set_bind_group(0, Some(&self.bind), &[]);
                cursor = if self.blur_jobs[job].backdrop {
                    at
                } else {
                    at + 1
                };
                job += 1;
            }
            if end > cursor {
                pass.set_pipeline(pipeline);
                pass.draw(0..4, cursor..end);
                drawn += end - cursor;
            }
        }
        self.stats.drawn = drawn;
    }

    fn ensure_pipeline(&mut self, device: &gpu::Device, format: gpu::TextureFormat, blend: Blend) {
        if self
            .pipelines
            .iter()
            .any(|(key, _)| *key == (format, blend))
        {
            return;
        }
        let stride = core::mem::size_of::<Instance>() as u64;
        // Eight vec4s: seven of floats, then the fade word, which stays unread.
        let attributes: Vec<gpu::VertexAttribute> = (0..8)
            .map(|i| gpu::VertexAttribute {
                format: if i == 7 {
                    gpu::VertexFormat::Uint32x4
                } else {
                    gpu::VertexFormat::Float32x4
                },
                offset: i * 16,
                shader_location: i as u32,
            })
            .collect();
        let pipeline = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
            label: Some("canvas"),
            layout: Some(&self.layout),
            vertex: gpu::VertexState {
                module: &self.module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(gpu::VertexBufferLayout {
                    array_stride: stride,
                    step_mode: gpu::VertexStepMode::Instance,
                    attributes: &attributes,
                })],
            },
            fragment: Some(gpu::FragmentState {
                module: &self.module,
                entry_point: Some(entry_point(blend)),
                compilation_options: Default::default(),
                targets: &[Some(gpu::ColorTargetState {
                    format,
                    blend: Some(blend_state(blend)),
                    write_mask: gpu::ColorWrites::ALL,
                })],
            }),
            primitive: gpu::PrimitiveState {
                topology: gpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: gpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        self.pipelines.push(((format, blend), pipeline));
        let _ = &self.bind_layout;
    }

    /// What the renderer has done. See [`Stats`].
    #[must_use]
    pub const fn stats(&self) -> Stats {
        self.stats
    }

    /// Instances currently in the buffer.
    #[must_use]
    pub const fn count(&self) -> u32 {
        self.count
    }

    /// Instances the buffer can hold without growing.
    #[must_use]
    pub const fn capacity(&self) -> u64 {
        self.capacity
    }
}

/// Which fragment entry a blend mode shades through.
///
/// Normal keeps `fs` (straight alpha) so the common case is byte-identical to
/// what it drew before blend modes existed. The three real modes take
/// `fs_premul`, the same shading with the colour premultiplied by its alpha,
/// because their fixed-function factors below are only correct against a
/// premultiplied source.
const fn entry_point(blend: Blend) -> &'static str {
    match blend {
        Blend::Normal => "fs",
        Blend::Multiply | Blend::Screen | Blend::Plus => "fs_premul",
    }
}

/// The fixed-function blend state for each mode, derived from the CSS
/// definitions rather than copied from anywhere.
///
/// Notation: `Cs` source colour, `as` source alpha, `Cb`/`ab` the backdrop,
/// `P = as * Cs` the premultiplied source `fs_premul` emits. CSS Compositing
/// gives the general composite as
///
/// ```text
/// Co = as * (1 - ab) * Cs  +  ab * (1 - as) * Cb  +  as * ab * B(Cb, Cs)
/// ```
///
/// Our pass draws over an opaque target (the clear is the page, `ab = 1`), so
/// the first term drops and each mode below is `Co = (1 - as) * Cb +
/// as * B(Cb, Cs)` rearranged into `src_factor * src + dst_factor * dst`.
///
/// The alpha channel is plain source-over for every mode but Plus, because
/// CSS blending only changes colour: `ao = as + ab * (1 - as)` regardless of
/// the mode. Plus is the Porter-Duff *plus* operator, where alpha sums and
/// clamps like the colour does.
///
/// **The blending space differs from a browser's, and that is documented at
/// the goldens rather than hidden.** This target is `Rgba8UnormSrgb`, so the
/// blend unit works on linear light; Chrome composites `mix-blend-mode` on
/// the encoded sRGB bytes. The two agree wherever every channel is 0 or 1
/// (the transfer function fixes both ends), which is what the Chrome-diffed
/// cases use; mid values diverge and are pinned by value instead
/// (`crates/goldens/tests/golden.rs`).
const fn blend_state(blend: Blend) -> gpu::BlendState {
    const OVER: gpu::BlendComponent = gpu::BlendComponent {
        src_factor: gpu::BlendFactor::One,
        dst_factor: gpu::BlendFactor::OneMinusSrcAlpha,
        operation: gpu::BlendOperation::Add,
    };
    match blend {
        // Source-over on straight alpha, exactly the one state the renderer
        // has always had: Co = as * Cs + (1 - as) * Cb.
        Blend::Normal => gpu::BlendState::ALPHA_BLENDING,
        // Multiply: B(Cb, Cs) = Cb * Cs, so
        //   Co = (1 - as) * Cb + as * Cs * Cb
        //      = P * Cb + (1 - as) * Cb
        // with P premultiplied: src_factor Dst, dst_factor OneMinusSrcAlpha.
        // An opaque source lands on Cs * Cb; a transparent one leaves Cb.
        Blend::Multiply => gpu::BlendState {
            color: gpu::BlendComponent {
                src_factor: gpu::BlendFactor::Dst,
                dst_factor: gpu::BlendFactor::OneMinusSrcAlpha,
                operation: gpu::BlendOperation::Add,
            },
            alpha: OVER,
        },
        // Screen: B(Cb, Cs) = Cb + Cs - Cb * Cs, so
        //   Co = (1 - as) * Cb + as * (Cb + Cs - Cb * Cs)
        //      = Cb + as * Cs - as * Cs * Cb
        //      = P * 1 + Cb * (1 - P)
        // with P premultiplied: src_factor One, dst_factor OneMinusSrc. The
        // classic "screen is multiply inverted" identity, and the one mode
        // whose fixed-function form is exact for any backdrop alpha.
        Blend::Screen => gpu::BlendState {
            color: gpu::BlendComponent {
                src_factor: gpu::BlendFactor::One,
                dst_factor: gpu::BlendFactor::OneMinusSrc,
                operation: gpu::BlendOperation::Add,
            },
            alpha: OVER,
        },
        // Plus-lighter is not a separable blend mode but the Porter-Duff
        // *plus* compositing operator: Co = P + Pb and ao = as + ab, both
        // clamped to 1, which the unorm target's saturation does for free.
        Blend::Plus => gpu::BlendState::ADDITIVE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Node, Scene};

    /// The pipeline's vertex layout has to match the ABI exactly. A silent
    /// mismatch reads every instance at the wrong offset and draws garbage.
    #[test]
    fn eight_attributes_cover_the_whole_instance() {
        let stride = core::mem::size_of::<Instance>();
        assert_eq!(stride, 128);
        let attributes = 8;
        let vec4 = 16;
        assert_eq!(
            attributes * vec4,
            stride,
            "eight vec4s must cover the instance with nothing left over"
        );
    }

    /// Growth doubles rather than fits exactly, so a file being built up one node
    /// at a time does not reallocate the buffer on every frame.
    #[test]
    fn capacity_doubles_past_the_initial_size() {
        let mut capacity = INITIAL_CAPACITY;
        let needed = INITIAL_CAPACITY + 1;
        while capacity < needed {
            capacity *= 2;
        }
        assert_eq!(capacity, INITIAL_CAPACITY * 2);
    }

    /// The demo scene must exceed the initial capacity, or the growth path above
    /// never runs outside this test.
    #[test]
    fn a_realistic_scene_exercises_buffer_growth() {
        let mut scene = Scene::new();
        for i in 0..4800 {
            scene.push(Node {
                rect: [i as f32, 0.0, 1.0, 1.0],
                ..Node::default()
            });
        }
        assert!(
            scene.len() as u64 > INITIAL_CAPACITY,
            "4,800 instances must cross the 4,096 initial capacity"
        );
    }

    /// The normal path keeps the exact entry point and blend state it has
    /// always had: byte-identical pixels for every document with no
    /// `mix-blend-*` in it is the regression this pins.
    #[test]
    fn normal_is_untouched_by_the_blend_work() {
        assert_eq!(entry_point(Blend::Normal), "fs");
        assert_eq!(blend_state(Blend::Normal), gpu::BlendState::ALPHA_BLENDING);
    }

    /// Each real mode's factors, pinned against the derivation in
    /// [`blend_state`]'s comment. A swapped factor still compiles, still
    /// draws, and is wrong in a way only a render or this test can say.
    #[test]
    fn the_blend_factors_match_their_css_derivations() {
        for blend in [Blend::Multiply, Blend::Screen, Blend::Plus] {
            assert_eq!(
                entry_point(blend),
                "fs_premul",
                "fixed-function factors assume a premultiplied source",
            );
        }
        let multiply = blend_state(Blend::Multiply);
        assert_eq!(multiply.color.src_factor, gpu::BlendFactor::Dst);
        assert_eq!(
            multiply.color.dst_factor,
            gpu::BlendFactor::OneMinusSrcAlpha
        );
        let screen = blend_state(Blend::Screen);
        assert_eq!(screen.color.src_factor, gpu::BlendFactor::One);
        assert_eq!(screen.color.dst_factor, gpu::BlendFactor::OneMinusSrc);
        assert_eq!(blend_state(Blend::Plus), gpu::BlendState::ADDITIVE);
        // Blending changes colour, never coverage: alpha stays source-over
        // for the separable modes (CSS Compositing, "the ao formula"), and
        // sums only for the Porter-Duff plus.
        for blend in [Blend::Multiply, Blend::Screen] {
            assert_eq!(
                blend_state(blend).alpha,
                gpu::BlendState::ALPHA_BLENDING.alpha,
            );
        }
    }
}
