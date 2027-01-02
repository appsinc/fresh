//! The exact path, rendered to a texture instead of a window.
//!
//! The same [`crate::Renderer`] the window draws with — not a
//! reimplementation. The goldens compare this against Chrome, and the export
//! path (D-34) writes its output to a file: one renderer, two sinks, so a
//! passing golden is evidence about the pixels an export produces.
//!
//! **Acquiring the device is the caller's job.** `register_wgsl_compiler` is
//! a `rune` function and this crate cannot call it (D-006); `goldens::gpu()`
//! and the desktop's export both register it before constructing a [`Gpu`].

use crate::{Renderer, Scene, View};
use rune_gpu as gpu;

use crate::image::Image;

/// A GPU, acquired once.
#[derive(Debug)]
pub struct Gpu {
    pub device: gpu::Device,
    pub queue: gpu::Queue,
    pub info: String,
}

/// One sRGB channel, 0..=1, as linear light.
///
/// The exact piecewise transform, not `powf(2.2)`: the approximation is wrong
/// by several 8-bit steps in the dark end, which is the end this matters in.
fn srgb_to_linear(c: f32) -> f64 {
    let c = f64::from(c);
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// The texture format the goldens render into.
///
/// `Rgba8UnormSrgb`, matching what a window surface uses, because the sRGB-ness
/// of the target is exactly what the de-gamma bug got wrong (D-065). Rendering
/// into a linear target would hide the thing being tested.
const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba8UnormSrgb;

/// Render a scene and read the pixels back.
///
/// # Errors
/// When the readback buffer cannot be mapped.
///
/// # Panics
/// If the device reports a size it then refuses to copy.
pub fn render(
    gpu_ctx: &Gpu,
    scene: &Scene,
    width: u32,
    height: u32,
    background: [f32; 4],
) -> Result<Image, String> {
    render_with(gpu_ctx, scene, width, height, background, None)
}

/// [`render`], with a glyph atlas for a scene that contains text.
///
/// **Separate rather than always required**, because almost every case is
/// rectangles and an atlas argument on all of them would be noise in the one
/// place a golden should be plain.
pub fn render_with(
    gpu_ctx: &Gpu,
    scene: &Scene,
    width: u32,
    height: u32,
    background: [f32; 4],
    atlas: Option<&typeset::atlas::Atlas>,
) -> Result<Image, String> {
    render_full(gpu_ctx, scene, width, height, background, atlas, &[])
}

/// [`render_with`], with decoded images for a scene that has image fills.
///
/// The images go up **before** the scene, because the upload is what
/// resolves each node's key into an atlas rect; handed over afterwards they
/// would draw as the plain-fill loading state, which is exactly what a
/// golden must be able to show on purpose by omitting them.
pub fn render_full(
    gpu_ctx: &Gpu,
    scene: &Scene,
    width: u32,
    height: u32,
    background: [f32; 4],
    atlas: Option<&typeset::atlas::Atlas>,
    images: &[crate::images::ImageUpload<'_>],
) -> Result<Image, String> {
    render_full_at_time(
        gpu_ctx, scene, width, height, background, atlas, images, 0.0,
    )
}

/// [`render_full`], with an explicit animation clock in seconds for live GPU
/// shader fills (`ViewUniform.flags[1]`).
#[allow(clippy::too_many_arguments)]
pub fn render_full_at_time(
    gpu_ctx: &Gpu,
    scene: &Scene,
    width: u32,
    height: u32,
    background: [f32; 4],
    atlas: Option<&typeset::atlas::Atlas>,
    images: &[crate::images::ImageUpload<'_>],
    time: f32,
) -> Result<Image, String> {
    let Gpu { device, queue, .. } = gpu_ctx;

    let texture = device.create_texture(&gpu::TextureDescriptor {
        label: Some("golden target"),
        size: gpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format: FORMAT,
        usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&gpu::TextureViewDescriptor::default());

    let mut renderer = Renderer::new(device);
    for image in images {
        renderer.upload_image(
            device,
            queue,
            image.key,
            image.width,
            image.height,
            image.pixels,
        );
    }
    renderer.upload(device, queue, &scene.draw_list());
    if let Some(atlas) = atlas {
        renderer.upload_glyphs(queue, atlas);
    }

    // The whole texture, one canvas unit per pixel, no pan or zoom: a golden
    // compares painting, and a transform would add a second thing to be wrong.
    let placement = crate::Placement {
        origin: [0.0, 0.0],
        size: [width as f32, height as f32],
        viewport: [width as f32, height as f32],
        scale: 1.0,
        // **The field the de-gamma bug was about.** The target is
        // `Rgba8UnormSrgb`, so the hardware encodes sRGB on write and the
        // shader must not do it again (D-065). Saying `false` here would
        // reproduce the original bug, which is why the golden catches it.
        srgb_blend: true,
    };
    renderer.set_time(time);
    renderer.set_view(queue, &View::default(), placement);

    // Row padding: a copy's bytes-per-row must be a multiple of 256.
    let unpadded = width * 4;
    let padded = unpadded.div_ceil(256) * 256;
    let readback = device.create_buffer(&gpu::BufferDescriptor {
        label: Some("golden readback"),
        size: u64::from(padded) * u64::from(height),
        usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&gpu::CommandEncoderDescriptor {
        label: Some("golden"),
    });
    // The blur passes, encoded before the main pass opens: exactly the
    // ordering the desktop's compositor uses, so a golden exercises the
    // same route a frame takes. A scene with no blurs encodes nothing.
    renderer.prepare(device, queue, &mut encoder, &View::default(), placement);
    {
        let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("golden pass"),
            color_attachments: &[Some(gpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: gpu::Operations {
                    // **Clear colours are linear, fills are sRGB.** The
                    // target is `Rgba8UnormSrgb`, so the hardware encodes on
                    // write and a clear value must therefore be given in
                    // linear light. Passing the sRGB value straight through
                    // put `#141416` on screen as `#4F4F53` — the inverse of
                    // the de-gamma bug, in the harness rather than the shader,
                    // and caught the first time this ran against Chrome.
                    load: gpu::LoadOp::Clear(gpu::Color {
                        r: srgb_to_linear(background[0]),
                        g: srgb_to_linear(background[1]),
                        b: srgb_to_linear(background[2]),
                        a: f64::from(background[3]),
                    }),
                    store: gpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        renderer.draw(device, &mut pass, FORMAT);
    }
    encoder.copy_texture_to_buffer(
        gpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: gpu::Origin3d::ZERO,
            aspect: gpu::TextureAspect::All,
        },
        gpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        gpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));

    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(gpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    device
        .poll(gpu::PollType::wait_indefinitely())
        .map_err(|e| format!("waiting for the GPU: {e:?}"))?;
    rx.recv()
        .map_err(|e| format!("readback never completed: {e}"))?
        .map_err(|e| format!("mapping the readback buffer: {e:?}"))?;

    let mapped = slice
        .get_mapped_range()
        .map_err(|e| format!("reading the mapped range: {e:?}"))?;
    let mut pixels = Vec::with_capacity((unpadded * height) as usize);
    for y in 0..height {
        let start = (y * padded) as usize;
        pixels.extend_from_slice(&mapped[start..start + unpadded as usize]);
    }
    drop(mapped);
    readback.unmap();

    Ok(Image::new(width, height, pixels))
}
