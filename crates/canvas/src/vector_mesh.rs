//! Dedicated GPU triangle mesh render pass for tessellated vector fills,
//! Boolean shapes with holes, and expanded strokes (`crates/vector`).
//!
//! Rune-free (D-006): uses `rune_gpu` only and shares the canvas `ViewUniform`
//! and sparse `ExtraRec` storage buffer so live animated WGSL shaders work on
//! arbitrary Bezier shapes with zero extra uniform plumbing.

use alloc::vec::Vec;

use rune_gpu as gpu;

use crate::scene::MeshVertex;

const VECTOR_SHADER: &str = include_str!("vector_mesh.wgsl");
const INITIAL_VERTICES: u64 = 64;
const INITIAL_INDICES: u64 = 192;

/// Assemble the vector mesh WGSL module with all 12 built-in shader presets.
#[must_use]
pub(crate) fn combined_vector_wgsl() -> String {
    format!("{VECTOR_SHADER}\n{}", shaders::presets_wgsl())
}

/// GPU pipeline, bind group, and dynamic vertex/index buffers for vector meshes.
pub(crate) struct VectorPass {
    module: gpu::ShaderModule,
    bind_layout: gpu::BindGroupLayout,
    pipeline_layout: gpu::PipelineLayout,
    pipelines: Vec<(gpu::TextureFormat, gpu::RenderPipeline)>,
    bind: gpu::BindGroup,
    vertex_buf: gpu::Buffer,
    vertex_capacity: u64,
    index_buf: gpu::Buffer,
    index_capacity: u64,
    index_count: u32,
}

impl VectorPass {
    /// Allocate pipeline-independent GPU resources for vector mesh rendering.
    #[must_use]
    pub(crate) fn new(device: &gpu::Device, uniform: &gpu::Buffer, extras: &gpu::Buffer) -> Self {
        let wgsl = combined_vector_wgsl();
        let module = device.create_shader_module(gpu::ShaderModuleDescriptor {
            label: Some("canvas vector mesh"),
            source: gpu::ShaderSource::Wgsl(wgsl.into()),
        });
        let bind_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("canvas vector mesh"),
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
                gpu::BindGroupLayoutEntry {
                    binding: 1,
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
        let pipeline_layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: Some("canvas vector mesh"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let bind = Self::make_bind_group(device, &bind_layout, uniform, extras);
        let vertex_buf = Self::vertex_buffer(device, INITIAL_VERTICES);
        let index_buf = Self::index_buffer(device, INITIAL_INDICES);
        Self {
            module,
            bind_layout,
            pipeline_layout,
            pipelines: Vec::new(),
            bind,
            vertex_buf,
            vertex_capacity: INITIAL_VERTICES,
            index_buf,
            index_capacity: INITIAL_INDICES,
            index_count: 0,
        }
    }

    fn make_bind_group(
        device: &gpu::Device,
        layout: &gpu::BindGroupLayout,
        uniform: &gpu::Buffer,
        extras: &gpu::Buffer,
    ) -> gpu::BindGroup {
        device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("canvas vector mesh"),
            layout,
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: extras.as_entire_binding(),
                },
            ],
        })
    }

    fn vertex_buffer(device: &gpu::Device, capacity: u64) -> gpu::Buffer {
        device.create_buffer(&gpu::BufferDescriptor {
            label: Some("canvas vector vertices"),
            size: capacity.max(1) * core::mem::size_of::<MeshVertex>() as u64,
            usage: gpu::BufferUsages::VERTEX | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn index_buffer(device: &gpu::Device, capacity: u64) -> gpu::Buffer {
        device.create_buffer(&gpu::BufferDescriptor {
            label: Some("canvas vector indices"),
            size: capacity.max(1) * core::mem::size_of::<u32>() as u64,
            usage: gpu::BufferUsages::INDEX | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Upload packed vector mesh vertices and indices, growing buffers and
    /// rebinding `extras` when needed. Empty mesh lists cost zero GPU writes.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn upload(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        vertices: &[MeshVertex],
        indices: &[u32],
        uniform: &gpu::Buffer,
        extras: &gpu::Buffer,
        extras_rebuilt: bool,
    ) {
        if extras_rebuilt {
            self.bind = Self::make_bind_group(device, &self.bind_layout, uniform, extras);
        }
        if vertices.is_empty() || indices.is_empty() {
            self.index_count = 0;
            return;
        }
        let needed_v = vertices.len() as u64;
        if needed_v > self.vertex_capacity {
            let mut next = self.vertex_capacity.max(1);
            while next < needed_v {
                next *= 2;
            }
            self.vertex_buf = Self::vertex_buffer(device, next);
            self.vertex_capacity = next;
        }
        let needed_i = indices.len() as u64;
        if needed_i > self.index_capacity {
            let mut next = self.index_capacity.max(1);
            while next < needed_i {
                next *= 2;
            }
            self.index_buf = Self::index_buffer(device, next);
            self.index_capacity = next;
        }
        queue.write_buffer(&self.vertex_buf, 0, bytemuck::cast_slice(vertices));
        queue.write_buffer(&self.index_buf, 0, bytemuck::cast_slice(indices));
        self.index_count = indices.len() as u32;
    }

    /// Draw all uploaded vector triangles into `pass`. No-op when empty.
    pub(crate) fn draw(
        &mut self,
        device: &gpu::Device,
        pass: &mut gpu::RenderPass<'_>,
        format: gpu::TextureFormat,
    ) {
        if self.index_count == 0 {
            return;
        }
        self.ensure_pipeline(device, format);
        let Some((_, pipeline)) = self.pipelines.iter().find(|(key, _)| *key == format) else {
            return;
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, Some(&self.bind), &[]);
        pass.set_vertex_buffer(0, self.vertex_buf.slice(..));
        pass.set_index_buffer(self.index_buf.slice(..), gpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.index_count, 0, 0..1);
    }

    fn ensure_pipeline(&mut self, device: &gpu::Device, format: gpu::TextureFormat) {
        if self.pipelines.iter().any(|(key, _)| *key == format) {
            return;
        }
        const fn attr(
            shader_location: u32,
            offset: u64,
            format: gpu::VertexFormat,
        ) -> gpu::VertexAttribute {
            gpu::VertexAttribute {
                format,
                offset,
                shader_location,
            }
        }
        let attributes = [
            attr(0, 0, gpu::VertexFormat::Float32x2),
            attr(1, 8, gpu::VertexFormat::Float32x2),
            attr(2, 16, gpu::VertexFormat::Float32x4),
            attr(3, 32, gpu::VertexFormat::Float32x4),
            attr(4, 48, gpu::VertexFormat::Float32x4),
        ];
        let pipeline = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
            label: Some("canvas vector mesh"),
            layout: Some(&self.pipeline_layout),
            vertex: gpu::VertexState {
                module: &self.module,
                entry_point: Some("vs_mesh"),
                compilation_options: Default::default(),
                buffers: &[Some(gpu::VertexBufferLayout {
                    array_stride: core::mem::size_of::<MeshVertex>() as u64,
                    step_mode: gpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            fragment: Some(gpu::FragmentState {
                module: &self.module,
                entry_point: Some("fs_mesh"),
                compilation_options: Default::default(),
                targets: &[Some(gpu::ColorTargetState {
                    format,
                    blend: Some(gpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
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
        self.pipelines.push((format, pipeline));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{MeshDraw, Scene, ShaderFill};
    use crate::view::{Placement, View};

    #[test]
    fn mesh_vertex_layout_is_64_bytes() {
        assert_eq!(core::mem::size_of::<MeshVertex>(), 64);
    }

    #[test]
    fn combined_vector_wgsl_is_balanced_and_has_expected_hooks() {
        let wgsl = combined_vector_wgsl();
        assert!(wgsl.contains("fn vs_mesh("));
        assert!(wgsl.contains("fn fs_mesh("));
        assert!(wgsl.contains("fn eval_builtin_shader("));
        assert!(wgsl.contains("@group(0) @binding(0) var<uniform> view: ViewUniform;"));
        assert!(wgsl.contains("@group(0) @binding(1) var<storage, read> extras: array<ExtraRec>;"));

        let (mut braces, mut parens, mut brackets) = (0_i32, 0_i32, 0_i32);
        for ch in wgsl.chars() {
            match ch {
                '{' => braces += 1,
                '}' => braces -= 1,
                '(' => parens += 1,
                ')' => parens -= 1,
                '[' => brackets += 1,
                ']' => brackets -= 1,
                _ => {}
            }
            assert!(braces >= 0 && parens >= 0 && brackets >= 0);
        }
        assert_eq!((braces, parens, brackets), (0, 0, 0));
    }

    #[test]
    fn scene_packs_solid_and_shader_meshes_with_culling() {
        let spec = shaders::ShaderSpec::from_preset("aurora").expect("aurora");
        let rect_mesh = vector::tessellate_fill(&vector::VectorPath::rect(20.0, 20.0, 0.0), 0.5);

        let mut scene = Scene::new();
        assert!(scene.is_empty());
        assert!(scene.meshes().is_empty());

        scene.push_mesh(MeshDraw {
            origin: [10.0, 15.0],
            vertices: rect_mesh.vertices.clone(),
            indices: rect_mesh.indices.clone(),
            fill: [1.0, 0.2, 0.3, 1.0],
            shader: None,
            clip: Some([0.0, 0.0, 50.0, 50.0]),
        });
        scene.push_mesh(MeshDraw {
            origin: [500.0, 500.0],
            vertices: rect_mesh.vertices,
            indices: rect_mesh.indices,
            fill: [0.0, 0.0, 0.0, 1.0],
            shader: Some(ShaderFill {
                preset_id: spec.preset_gpu_id(),
                params: spec.pack_uniforms(),
            }),
            clip: None,
        });

        assert!(!scene.is_empty());
        assert_eq!(scene.meshes().len(), 2);

        let full = scene.draw_list();
        assert_eq!(full.extras.len(), 1);
        assert_eq!(full.mesh_vertices.len(), 8);
        assert_eq!(full.mesh_indices.len(), 12);
        assert_eq!(full.mesh_vertices[0].pos, [10.0, 15.0]);
        assert_eq!(full.mesh_vertices[0].meta, [0.0, 0.0, 1.0, 0.0]);
        assert_eq!(full.mesh_vertices[0].clip, [0.0, 0.0, 50.0, 50.0]);
        assert_eq!(
            full.mesh_vertices[4].meta,
            [1.0, spec.preset_gpu_id() as f32, 0.0, 0.0]
        );
        // Second mesh indices are offset by first mesh vertex count (4).
        assert!(full.mesh_indices[6..].iter().all(|&i| i >= 4));

        let at = Placement {
            origin: [0.0, 0.0],
            size: [100.0, 100.0],
            viewport: [100.0, 100.0],
            scale: 1.0,
            srgb_blend: false,
        };
        let visible = scene.visible_draw_list(&View::default(), at);
        assert_eq!(visible.mesh_vertices.len(), 4);
        assert_eq!(visible.mesh_indices.len(), 6);
        assert!(visible.extras.is_empty(), "offscreen shader mesh is culled");
    }
}
