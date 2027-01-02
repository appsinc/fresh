//! Sparse GPU storage buffer (`@binding(5)`) and combined WGSL assembly for
//! live procedural shaders (`crates/shaders`) and non-destructive photo grading
//! (`crates/photo`).
//!
//! Kept in its own module so `render.rs` stays well under the 800-line cap and
//! ordinary scenes without shaders or photo grades pay only a single 256-byte
//! zeroed placeholder record.

use rune_gpu as gpu;

use crate::scene::ExtraRec;

/// Base canvas shader: geometry, gradients, shadows, dashes, and image fills.
const BASE_SHADER: &str = concat!(include_str!("canvas.wgsl"), include_str!("image_fill.wgsl"));

/// Assemble the full canvas WGSL module by appending the built-in shader preset
/// library and the non-destructive photo grading module.
#[must_use]
pub(crate) fn combined_wgsl() -> String {
    format!(
        "{BASE_SHADER}\n{}\n{}",
        shaders::presets_wgsl(),
        photo::photo_grade_wgsl(),
    )
}

/// Allocate the `@binding(5)` read-only storage buffer holding `capacity`
/// [`ExtraRec`] slots (at least 1 so the binding is always valid on Metal,
/// Vulkan, and DX12).
#[must_use]
pub(crate) fn extras_buffer(device: &gpu::Device, capacity: u64) -> gpu::Buffer {
    let slots = capacity.max(1);
    device.create_buffer(&gpu::BufferDescriptor {
        label: Some("canvas extras"),
        size: slots * core::mem::size_of::<ExtraRec>() as u64,
        usage: gpu::BufferUsages::STORAGE | gpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Upload `extras` into the GPU buffer, growing it when needed. Returns `true`
/// if the buffer was reallocated and the bind group must be rebuilt.
pub(crate) fn sync_extras(
    device: &gpu::Device,
    queue: &gpu::Queue,
    buffer: &mut gpu::Buffer,
    capacity: &mut u64,
    extras: &[ExtraRec],
) -> bool {
    let needed = (extras.len() as u64).max(1);
    let mut reallocated = false;
    if needed > *capacity {
        let mut next = (*capacity).max(1);
        while next < needed {
            next *= 2;
        }
        *buffer = extras_buffer(device, next);
        *capacity = next;
        reallocated = true;
    }
    if extras.is_empty() {
        let zero = ExtraRec::default();
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&zero));
    } else {
        queue.write_buffer(buffer, 0, bytemuck::cast_slice(extras));
    }
    reallocated
}

/// Build the shared canvas bind group layout (bindings 0..=5).
#[must_use]
pub(crate) fn bind_group_layout(device: &gpu::Device) -> gpu::BindGroupLayout {
    device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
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
            // Bound whether or not the scene has text: a pipeline's bind group
            // layout is fixed, so a conditional binding would mean a second
            // pipeline and a second draw call for interleaved glyphs.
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
            // Per-instance paint records indexed by instance_index.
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
            // Shared image atlas, always bound for the same single-pipeline reason.
            gpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: gpu::ShaderStages::FRAGMENT,
                count: None,
                ty: gpu::BindingType::Texture {
                    sample_type: gpu::TextureSampleType::Float { filterable: true },
                    view_dimension: gpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            },
            // Sparse 256-byte shader parameter and photo grade records.
            gpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: gpu::ShaderStages::FRAGMENT,
                count: None,
                ty: gpu::BindingType::Buffer {
                    ty: gpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            },
        ],
    })
}

/// Build the shared canvas bind group (bindings 0..=5).
#[must_use]
pub(crate) fn bind_group(
    device: &gpu::Device,
    layout: &gpu::BindGroupLayout,
    uniform: &gpu::Buffer,
    atlas_view: &gpu::TextureView,
    sampler: &gpu::Sampler,
    paint: &gpu::Buffer,
    image_view: &gpu::TextureView,
    extras: &gpu::Buffer,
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
            gpu::BindGroupEntry {
                binding: 4,
                resource: gpu::BindingResource::TextureView(image_view),
            },
            gpu::BindGroupEntry {
                binding: 5,
                resource: extras.as_entire_binding(),
            },
        ],
    })
}
