//! What 500 image fills cost a frame: measured, never assumed.
//!
//! `0045-shapes-images-assets` claims the 10k-layer budget holds with 500
//! images, and `0005-canvas-renderer.md` is explicit that numbers are
//! budgets until a run labels them measurements. This is the run. It prints
//! a MEASUREMENT and asserts only sanity (the blur cost test's pattern,
//! `blur_pins.rs`): the measured quantity is the deliverable, and a tight
//! assertion on someone else's GPU is a flake, not a budget.
//!
//! Unlike the blur cost test this one keeps **one renderer across frames**,
//! because that is what a real frame pays: the 500 decoded images are
//! resident in the atlas and the scene is uploaded once, so the loop times
//! encode, submit and GPU completion alone, with the uploads measured
//! separately.

use canvas::view::{Placement, View};
use canvas::{Node, Renderer, Scene};
use goldens::offscreen;
use rune_gpu as gpu;

const WIDTH: u32 = 1000;
const HEIGHT: u32 = 800;

/// 25 columns by 20 rows of image-filled cells.
const COUNT: usize = 500;

/// One distinct 64x64 image per cell, so the atlas holds 500 real entries
/// (and has to grow from its 1024 start to hold them), not one entry
/// referenced 500 times.
fn images() -> Vec<Vec<u8>> {
    (0..COUNT)
        .map(|i| {
            (0..64 * 64 * 4)
                .map(|p| ((p as usize).wrapping_mul(31).wrapping_add(i * 7) & 0xFF) as u8)
                .collect()
        })
        .collect()
}

fn scene(with_images: bool) -> Scene {
    let mut scene = Scene::new();
    for i in 0..COUNT {
        #[allow(clippy::cast_precision_loss)]
        let (col, row) = ((i % 25) as f32, (i / 25) as f32);
        scene.push(Node {
            rect: [col * 40.0 + 2.0, row * 40.0 + 2.0, 36.0, 36.0],
            radii: [4.0; 4],
            fill: [0.2, 0.3, 0.8, 1.0],
            image: with_images.then(|| canvas::ImageFill {
                key: canvas::ImageKey::of(&format!("bench-{i}.png")),
                fit: canvas::Fit::Cover,
                position: [0.5, 0.5],
                tile: false,
                opacity: 1.0,
            }),
            ..Node::default()
        });
    }
    scene
}

#[test]
fn five_hundred_image_fills_cost_is_measured_not_assumed() {
    let ctx = offscreen::gpu().expect("a GPU");
    let device = &ctx.device;
    let queue = &ctx.queue;

    const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba8UnormSrgb;
    let texture = device.create_texture(&gpu::TextureDescriptor {
        label: Some("image cost target"),
        size: gpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format: FORMAT,
        usage: gpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&gpu::TextureViewDescriptor::default());
    let at = Placement {
        origin: [0.0, 0.0],
        size: [WIDTH as f32, HEIGHT as f32],
        viewport: [WIDTH as f32, HEIGHT as f32],
        scale: 1.0,
        srgb_blend: true,
    };

    let mut renderer = Renderer::new(device);

    // The uploads, timed on their own: decode-to-resident is a one-off cost
    // a frame never pays again, so it must not pollute the frame numbers.
    let pixels = images();
    let upload_started = std::time::Instant::now();
    for (i, image) in pixels.iter().enumerate() {
        let new = renderer.upload_image(device, queue, &format!("bench-{i}.png"), 64, 64, image);
        assert!(new, "every bench image is distinct and lands");
    }
    let uploads = upload_started.elapsed();

    // One frame of the given scene: encode, submit, wait for the GPU.
    let mut frame = |scene: &Scene, upload: bool| {
        if upload {
            renderer.upload(device, queue, &scene.draw_list());
            renderer.set_view(queue, &View::default(), at);
        }
        let mut encoder = device.create_command_encoder(&gpu::CommandEncoderDescriptor {
            label: Some("image cost"),
        });
        renderer.prepare(device, queue, &mut encoder, &View::default(), at);
        {
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: Some("image cost pass"),
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: gpu::LoadOp::Clear(gpu::Color::WHITE),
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
        queue.submit(Some(encoder.finish()));
        device
            .poll(gpu::PollType::wait_indefinitely())
            .expect("the GPU finishes the frame");
    };

    let mut time = |scene: &Scene| {
        frame(scene, true);
        for _ in 0..3 {
            frame(scene, false);
        }
        let mut samples = Vec::new();
        for _ in 0..30 {
            let started = std::time::Instant::now();
            frame(scene, false);
            samples.push(started.elapsed());
        }
        canvas::bench::Percentiles::of(&mut samples)
    };

    let plain = time(&scene(false));
    let imaged = time(&scene(true));

    println!(
        "MEASUREMENT ({}): one encoded-to-complete frame, {WIDTH}x{HEIGHT}, {COUNT} nodes\n\
         500 distinct 64x64 uploads (atlas growth included): {uploads:?}\n\
         plain fills: p50 {:?} p95 {:?}\n\
         image fills: p50 {:?} p95 {:?}\n\
         image cost at p50: {:?}",
        ctx.info,
        plain.p50,
        plain.p95,
        imaged.p50,
        imaged.p95,
        imaged.p50.saturating_sub(plain.p50),
    );

    // The apparatus check: the timed draw really covered all 500 instances.
    // Sampling correctness is the Chrome-diffed goldens' job; cost is this
    // test's, and a loop that timed an empty pass would read as free.
    assert_eq!(renderer.stats().drawn, COUNT as u32);

    // Sanity only: the measurement is the deliverable. On hardware a frame
    // of 500 textured quads near a quarter second means the path broke; on
    // a software rasteriser (CI runs lavapipe) every fragment is CPU work,
    // so the cap scales rather than failing the one environment outside a
    // Mac that runs this at all.
    let software = ctx.info.contains("llvmpipe") || ctx.info.contains("SwiftShader");
    let cap = std::time::Duration::from_millis(if software { 2000 } else { 250 });
    assert!(
        imaged.p50 < cap,
        "a 500-image frame took {:?} against the {cap:?} sanity cap ({})",
        imaged.p50,
        ctx.info,
    );
}
