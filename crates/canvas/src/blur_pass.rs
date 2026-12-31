//! The GPU half of blur: offscreen textures, the separable passes, and the
//! composite back into the main pass.
//!
//! Split from `render.rs` at the 800-line cap, and the seam is real: nothing
//! here decides *what* is blurred — `blur.rs` owns the geometry and the LOD
//! rule, the draw list carries the jobs — this file owns textures, pipelines
//! and encoding. `blur.wgsl` holds the arithmetic.
//!
//! A job costs three encoded passes: the region's instances rendered into an
//! offscreen texture, a horizontal Gaussian into its twin, a vertical one
//! back. All three run **before Rune's main pass opens** (they are encoded
//! earlier on the same encoder), so the main pass just samples finished
//! textures. The passes re-encode only when the scene or the zoom changes;
//! a pan moves the composite quads through the view uniform and encodes
//! nothing, which keeps "a pan writes the uniform and nothing else" true
//! with blurs on screen.

use alloc::vec::Vec;

use rune_gpu as gpu;

use crate::blur::{BlurJob, FULL_RES_SIGMA, lod};
use crate::scene::{Blend, Run};
use crate::view::ViewUniform;

const SHADER: &str = include_str!("blur.wgsl");

/// The offscreen format. Plain Unorm rather than sRGB **on purpose**: the
/// region render writes with its sRGB flag off, so the texels are encoded
/// sRGB and the Gaussian averages encoded values — which is the space a
/// browser runs `filter` and `backdrop-filter` in. The composite decodes
/// once at the end when the target wants linear on write.
pub(crate) const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba8Unorm;

/// The widest kernel a pass runs: 3 * [`FULL_RES_SIGMA`], because the LOD
/// rule has already downsampled anything that would need more.
const MAX_RADIUS: f32 = 3.0 * FULL_RES_SIGMA;

/// Offscreen textures are capped per side; a region larger than this at its
/// LOD is rendered coarser rather than refused. Documented, not silent.
const MAX_SIDE: u32 = 4096;

/// What `blur.wgsl`'s `Patch` uniform reads, row for row.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PatchUniform {
    rect: [f32; 4],
    radii: [f32; 4],
    region: [f32; 4],
    clip: [f32; 4],
    params: [f32; 4],
}

/// One job's living GPU state. The buffers ride along so nothing a bind
/// group references can be dropped out from under it.
struct JobResources {
    _scene_uniform: gpu::Buffer,
    scene_bind: gpu::BindGroup,
    view_a: gpu::TextureView,
    view_b: gpu::TextureView,
    blur_h: gpu::BindGroup,
    blur_v: gpu::BindGroup,
    patch_bind: gpu::BindGroup,
    _blur_uniforms: [gpu::Buffer; 2],
    _patch_uniform: gpu::Buffer,
    _textures: [gpu::Texture; 2],
}

/// The blur phase: pipelines once, resources per job.
pub(crate) struct BlurPhase {
    module: gpu::ShaderModule,
    blur_bind_layout: gpu::BindGroupLayout,
    blur_pipeline: Option<gpu::RenderPipeline>,
    patch_bind_layout: gpu::BindGroupLayout,
    patch_layout: gpu::PipelineLayout,
    patch_pipelines: Vec<(gpu::TextureFormat, gpu::RenderPipeline)>,
    sampler: gpu::Sampler,
    jobs: Vec<JobResources>,
    /// What the standing textures were rendered for: the upload counter and
    /// the pixel scale. A pan changes neither; an edit or a zoom changes one.
    fingerprint: Option<(u64, u32)>,
}

impl BlurPhase {
    pub(crate) fn new(device: &gpu::Device) -> Self {
        let module = device.create_shader_module(gpu::ShaderModuleDescriptor {
            label: Some("canvas blur"),
            source: gpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let texture = gpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: gpu::ShaderStages::FRAGMENT,
            count: None,
            ty: gpu::BindingType::Texture {
                sample_type: gpu::TextureSampleType::Float { filterable: true },
                view_dimension: gpu::TextureViewDimension::D2,
                multisampled: false,
            },
        };
        let sampler_entry = gpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: gpu::ShaderStages::FRAGMENT,
            count: None,
            ty: gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
        };
        let uniform = |binding: u32, visibility: gpu::ShaderStages| gpu::BindGroupLayoutEntry {
            binding,
            visibility,
            count: None,
            ty: gpu::BindingType::Buffer {
                ty: gpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
        };
        let blur_bind_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("canvas blur pass"),
            entries: &[
                texture,
                sampler_entry,
                uniform(2, gpu::ShaderStages::FRAGMENT),
            ],
        });
        let patch_bind_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("canvas blur patch"),
            entries: &[
                uniform(0, gpu::ShaderStages::VERTEX_FRAGMENT),
                gpu::BindGroupLayoutEntry {
                    binding: 1,
                    ..texture
                },
                gpu::BindGroupLayoutEntry {
                    binding: 2,
                    ..sampler_entry
                },
                uniform(3, gpu::ShaderStages::VERTEX_FRAGMENT),
            ],
        });
        let patch_layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: Some("canvas blur patch"),
            bind_group_layouts: &[Some(&patch_bind_layout)],
            immediate_size: 0,
        });
        // Linear and clamped: the passes sample between texels on purpose
        // (the composite upsamples an LOD texture), and past the edge the
        // region's own 3-sigma pad means clamping reads what a wider render
        // would have.
        let sampler = device.create_sampler(&gpu::SamplerDescriptor {
            label: Some("canvas blur"),
            mag_filter: gpu::FilterMode::Linear,
            min_filter: gpu::FilterMode::Linear,
            ..gpu::SamplerDescriptor::default()
        });
        Self {
            module,
            blur_bind_layout,
            blur_pipeline: None,
            patch_bind_layout,
            patch_layout,
            patch_pipelines: Vec::new(),
            sampler,
            jobs: Vec::new(),
            fingerprint: None,
        }
    }

    /// Whether every job the draw list carries has living textures: the
    /// gate `draw` checks before routing around a blurred node, so a caller
    /// that never called `prepare` gets sharp nodes rather than holes.
    pub(crate) fn ready(&self, jobs: usize) -> bool {
        self.jobs.len() == jobs
    }

    /// Drop the standing work when the scene has no blurs.
    pub(crate) fn clear(&mut self) {
        self.jobs.clear();
        self.fingerprint = None;
    }

    /// Whether the standing textures already show this scene at this scale.
    pub(crate) fn is_current(&self, uploads: u64, s: f32) -> bool {
        self.fingerprint == Some((uploads, s.to_bits())) && !self.jobs.is_empty()
    }

    fn blur_pipeline(&mut self, device: &gpu::Device) {
        if self.blur_pipeline.is_some() {
            return;
        }
        let layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: Some("canvas blur pass"),
            bind_group_layouts: &[Some(&self.blur_bind_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
            label: Some("canvas blur pass"),
            layout: Some(&layout),
            vertex: gpu::VertexState {
                module: &self.module,
                entry_point: Some("vs_blur"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(gpu::FragmentState {
                module: &self.module,
                entry_point: Some("fs_blur"),
                compilation_options: Default::default(),
                targets: &[Some(gpu::ColorTargetState {
                    format: FORMAT,
                    // A full copy, not a blend: the pass owns every texel.
                    blend: None,
                    write_mask: gpu::ColorWrites::ALL,
                })],
            }),
            primitive: gpu::PrimitiveState {
                topology: gpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: gpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        self.blur_pipeline = Some(pipeline);
    }

    /// The composite pipeline for a main-pass target format, built on first
    /// sight of it like the canvas pipelines are.
    pub(crate) fn ensure_patch(&mut self, device: &gpu::Device, format: gpu::TextureFormat) {
        if self.patch_pipelines.iter().any(|(key, _)| *key == format) {
            return;
        }
        let pipeline = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
            label: Some("canvas blur composite"),
            layout: Some(&self.patch_layout),
            vertex: gpu::VertexState {
                module: &self.module,
                entry_point: Some("vs_patch"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(gpu::FragmentState {
                module: &self.module,
                entry_point: Some("fs_patch"),
                compilation_options: Default::default(),
                targets: &[Some(gpu::ColorTargetState {
                    format,
                    // The patch arrives premultiplied, so source-over is
                    // One / OneMinusSrcAlpha.
                    blend: Some(gpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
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
        self.patch_pipelines.push((format, pipeline));
    }

    /// Rebuild every job's textures, uniforms and bind groups for the
    /// current scene and scale, then mark the fingerprint. `canvas_bind` is
    /// a closure because the canvas bind group layout, atlas and paint
    /// buffer live on the renderer and only it can assemble one around a
    /// job's own view uniform.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn rebuild(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        jobs: &[BlurJob],
        s: f32,
        uploads: u64,
        main_uniform: &gpu::Buffer,
        canvas_bind: &dyn Fn(&gpu::Buffer) -> gpu::BindGroup,
    ) {
        self.blur_pipeline(device);
        self.jobs.clear();
        for job in jobs {
            let sigma_px = job.sigma * s;
            let k = lod(sigma_px);
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let size = |canvas: f32| ((canvas * s / k as f32).ceil() as u32).clamp(1, MAX_SIDE);
            let (tw, th) = (size(job.region[2]), size(job.region[3]));
            // The texture covers whole texels, so the region the composite
            // maps onto it grows to match; a mismatch here would scale the
            // patch by up to a texel and read as a smeared edge.
            let effective = [
                job.region[0],
                job.region[1],
                tw as f32 * k as f32 / s,
                th as f32 * k as f32 / s,
            ];
            let texture = |label| {
                device.create_texture(&gpu::TextureDescriptor {
                    label: Some(label),
                    size: gpu::Extent3d {
                        width: tw,
                        height: th,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: gpu::TextureDimension::D2,
                    format: FORMAT,
                    usage: gpu::TextureUsages::RENDER_ATTACHMENT
                        | gpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
            };
            let tex_a = texture("canvas blur a");
            let tex_b = texture("canvas blur b");
            let view_a = tex_a.create_view(&gpu::TextureViewDescriptor::default());
            let view_b = tex_b.create_view(&gpu::TextureViewDescriptor::default());

            // The region render's view: canvas units to texture pixels, the
            // region's corner at the origin, no sRGB encode on write so the
            // texels stay encoded (see `FORMAT`).
            let rs = s / k as f32;
            let scene_view = ViewUniform {
                transform: [rs, rs, -effective[0] * rs, -effective[1] * rs],
                viewport: [tw as f32, th as f32, tw as f32, th as f32],
                flags: [0.0; 4],
            };
            let uniform_buffer = |label: &str, bytes: &[u8]| {
                let buffer = device.create_buffer(&gpu::BufferDescriptor {
                    label: Some(label),
                    size: bytes.len() as u64,
                    usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                queue.write_buffer(&buffer, 0, bytes);
                buffer
            };
            let scene_uniform =
                uniform_buffer("canvas blur scene view", bytemuck::bytes_of(&scene_view));
            let scene_bind = canvas_bind(&scene_uniform);

            let sigma_tex = sigma_px / k as f32;
            let radius = (3.0 * sigma_tex).ceil().clamp(0.0, MAX_RADIUS);
            let blur_dir = |dx: f32, dy: f32| [dx, dy, sigma_tex, radius];
            let h_uniform =
                uniform_buffer("canvas blur h", bytemuck::bytes_of(&blur_dir(1.0, 0.0)));
            let v_uniform =
                uniform_buffer("canvas blur v", bytemuck::bytes_of(&blur_dir(0.0, 1.0)));
            let blur_bind = |view: &gpu::TextureView, uniform: &gpu::Buffer| {
                device.create_bind_group(&gpu::BindGroupDescriptor {
                    label: Some("canvas blur pass"),
                    layout: &self.blur_bind_layout,
                    entries: &[
                        gpu::BindGroupEntry {
                            binding: 0,
                            resource: gpu::BindingResource::TextureView(view),
                        },
                        gpu::BindGroupEntry {
                            binding: 1,
                            resource: gpu::BindingResource::Sampler(&self.sampler),
                        },
                        gpu::BindGroupEntry {
                            binding: 2,
                            resource: uniform.as_entire_binding(),
                        },
                    ],
                })
            };
            let blur_h = blur_bind(&view_a, &h_uniform);
            let blur_v = blur_bind(&view_b, &v_uniform);

            let patch = PatchUniform {
                rect: job.rect,
                radii: job.radii,
                region: effective,
                clip: job.clip,
                params: [job.angle, f32::from(u8::from(job.backdrop)), 0.0, 0.0],
            };
            let patch_uniform = uniform_buffer("canvas blur patch", bytemuck::bytes_of(&patch));
            let patch_bind = device.create_bind_group(&gpu::BindGroupDescriptor {
                label: Some("canvas blur patch"),
                layout: &self.patch_bind_layout,
                entries: &[
                    gpu::BindGroupEntry {
                        binding: 0,
                        resource: main_uniform.as_entire_binding(),
                    },
                    gpu::BindGroupEntry {
                        binding: 1,
                        resource: gpu::BindingResource::TextureView(&view_a),
                    },
                    gpu::BindGroupEntry {
                        binding: 2,
                        resource: gpu::BindingResource::Sampler(&self.sampler),
                    },
                    gpu::BindGroupEntry {
                        binding: 3,
                        resource: patch_uniform.as_entire_binding(),
                    },
                ],
            });

            self.jobs.push(JobResources {
                _scene_uniform: scene_uniform,
                scene_bind,
                view_a,
                view_b,
                blur_h,
                blur_v,
                patch_bind,
                _blur_uniforms: [h_uniform, v_uniform],
                _patch_uniform: patch_uniform,
                _textures: [tex_a, tex_b],
            });
        }
        self.fingerprint = Some((uploads, s.to_bits()));
    }

    /// Encode every job's three passes, in job order, onto `encoder` —
    /// which the caller has not yet opened its main pass on, so these run
    /// first. `pipelines` is the renderer's cache; the blends the region
    /// renders need were ensured for [`FORMAT`] before this was called.
    pub(crate) fn encode(
        &self,
        encoder: &mut gpu::CommandEncoder,
        instances: &gpu::Buffer,
        runs: &[Run],
        jobs: &[BlurJob],
        pipelines: &[((gpu::TextureFormat, Blend), gpu::RenderPipeline)],
    ) {
        let Some(blur_pipeline) = self.blur_pipeline.as_ref() else {
            return;
        };
        let find = |blend: Blend| {
            pipelines
                .iter()
                .find(|(key, _)| *key == (FORMAT, blend))
                .map(|(_, p)| p)
        };
        for (job, r) in jobs.iter().zip(&self.jobs) {
            // Pass one: the region's content, over transparency.
            {
                let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                    label: Some("canvas blur region"),
                    color_attachments: &[Some(gpu::RenderPassColorAttachment {
                        view: &r.view_a,
                        depth_slice: None,
                        resolve_target: None,
                        ops: gpu::Operations {
                            load: gpu::LoadOp::Clear(gpu::Color::TRANSPARENT),
                            store: gpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, Some(&r.scene_bind), &[]);
                pass.set_vertex_buffer(0, instances.slice(..));
                if job.backdrop {
                    // Everything painted before the node, run by run, with
                    // each run's own blend, cut at the node.
                    for run in runs {
                        if run.start >= job.at {
                            break;
                        }
                        let end = (run.start + run.count).min(job.at);
                        let Some(pipeline) = find(run.blend) else {
                            continue;
                        };
                        pass.set_pipeline(pipeline);
                        pass.draw(0..4, run.start..end);
                    }
                } else {
                    // The node's own painting alone. Source-over: the module
                    // docs on `blur` record that a blurred node's blend mode
                    // is not honoured.
                    let Some(pipeline) = find(Blend::Normal) else {
                        continue;
                    };
                    pass.set_pipeline(pipeline);
                    pass.draw(0..4, job.at..job.at + 1);
                }
            }
            // Passes two and three: the separable Gaussian, there and back.
            for (source_bind, target) in [(&r.blur_h, &r.view_b), (&r.blur_v, &r.view_a)] {
                let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                    label: Some("canvas blur gaussian"),
                    color_attachments: &[Some(gpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: gpu::Operations {
                            load: gpu::LoadOp::Clear(gpu::Color::TRANSPARENT),
                            store: gpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(blur_pipeline);
                pass.set_bind_group(0, Some(source_bind), &[]);
                pass.draw(0..3, 0..1);
            }
        }
    }

    /// Draw one job's blurred patch into the main pass. The caller restores
    /// the canvas pipeline and bind group afterwards.
    pub(crate) fn composite(
        &self,
        pass: &mut gpu::RenderPass<'_>,
        format: gpu::TextureFormat,
        job: usize,
    ) {
        let Some((_, pipeline)) = self.patch_pipelines.iter().find(|(key, _)| *key == format)
        else {
            return;
        };
        let Some(r) = self.jobs.get(job) else {
            return;
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, Some(&r.patch_bind), &[]);
        pass.draw(0..4, 0..1);
    }
}
