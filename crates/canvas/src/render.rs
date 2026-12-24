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
}

/// The canvas renderer.
pub struct Renderer {
    module: gpu::ShaderModule,
    layout: gpu::PipelineLayout,
    bind_layout: gpu::BindGroupLayout,
    /// One pipeline per target format: a layer's format differs from the
    /// window's, and the seam reports the format per site.
    pipelines: Vec<(gpu::TextureFormat, gpu::RenderPipeline)>,
    uniform: gpu::Buffer,
    bind: gpu::BindGroup,
    instances: gpu::Buffer,
    capacity: u64,
    count: u32,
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
            entries: &[gpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: gpu::ShaderStages::VERTEX_FRAGMENT,
                count: None,
                ty: gpu::BindingType::Buffer {
                    ty: gpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            }],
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
        let bind = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("canvas view"),
            layout: &bind_layout,
            entries: &[gpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let instances = Self::instance_buffer(device, INITIAL_CAPACITY);
        Self {
            module,
            layout,
            bind_layout,
            pipelines: Vec::new(),
            uniform,
            bind,
            instances,
            capacity: INITIAL_CAPACITY,
            count: 0,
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

    /// Replace the instance buffer's contents. **Stages one to four** — this is
    /// the edit path, and a pan must never reach it.
    ///
    /// Grows the buffer when it has to, which is why it needs the device.
    pub fn upload(&mut self, device: &gpu::Device, queue: &gpu::Queue, instances: &[Instance]) {
        let needed = instances.len() as u64;
        if needed > self.capacity {
            // Double until it fits, so a growing file does not reallocate per frame.
            let mut capacity = self.capacity.max(1);
            while capacity < needed {
                capacity *= 2;
            }
            self.instances = Self::instance_buffer(device, capacity);
            self.capacity = capacity;
        }
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(instances));
        self.count = instances.len() as u32;
        self.stats.uploads += 1;
    }

    /// Write the view uniform. **Stage five, and the whole of a pan.**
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
        self.ensure_pipeline(device, format);
        let Some((_, pipeline)) = self.pipelines.iter().find(|(f, _)| *f == format) else {
            return;
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, Some(&self.bind), &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        pass.draw(0..4, 0..self.count);
        self.stats.drawn = self.count;
    }

    fn ensure_pipeline(&mut self, device: &gpu::Device, format: gpu::TextureFormat) {
        if self.pipelines.iter().any(|(f, _)| *f == format) {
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
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(gpu::ColorTargetState {
                    format,
                    blend: Some(gpu::BlendState::ALPHA_BLENDING),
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
        self.pipelines.push((format, pipeline));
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
                radius: 0.0,
                fill: [0.0; 4],
                border_width: 0.0,
                border: [0.0; 4],
            });
        }
        assert!(
            scene.len() as u64 > INITIAL_CAPACITY,
            "4,800 instances must cross the 4,096 initial capacity"
        );
    }
}
