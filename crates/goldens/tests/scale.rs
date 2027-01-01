//! The 10k file on a real device: the scale proof's GPU half (0046).
//!
//! `canvas::bench` asserts the CPU budgets over `canvas::file::file_of`; what
//! it cannot see is the renderer. These tests put the structured 10k file
//! through the same `Renderer` the window uses and check the two claims that
//! make a big file pannable:
//!
//! 1. **A pan re-emits nothing.** The instance buffer is written once, at
//!    upload; a pan is a view-uniform write and the standing blur textures
//!    move with it. `canvas::Stats` is the apparatus, exactly as
//!    `0005-latency-benchmark` intended it.
//! 2. **The draw is bounded by what is visible**, not by the 10,000 nodes in
//!    the file: culling is what turns file size into view size.
//!
//! The frame cost itself is **measured, not budgeted**: no spec budget exists
//! for the GPU half of a pan (the CPU budgets in `0005-canvas-renderer.md`
//! stop at submit), so the cost test prints percentiles under a MEASUREMENT
//! label and asserts only sanity, scaled for the software rasteriser CI runs
//! (lavapipe), the same shape as `blur_pins.rs`.

use std::time::Duration;

use canvas::{Placement, Renderer, Scene, View};
use goldens::offscreen;
use rune_gpu as gpu;

const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Rgba8UnormSrgb;
const WIDTH: u32 = 1200;
const HEIGHT: u32 = 900;

/// The editor-shaped placement: the whole target is the canvas slot.
fn placement() -> Placement {
    Placement {
        origin: [0.0, 0.0],
        size: [WIDTH as f32, HEIGHT as f32],
        viewport: [WIDTH as f32, HEIGHT as f32],
        scale: 1.0,
        srgb_blend: true,
    }
}

/// A view that can see a couple of frames of the file: enough that the draw
/// is a real workload, nowhere near all forty.
fn view() -> View {
    View {
        pan: [0.0, 0.0],
        zoom: 0.5,
    }
}

/// One frame: blur prepares, the pass, the draw, submit, and wait for idle.
/// Waiting is what makes a timed loop measure GPU work instead of queueing.
fn frame(
    gpu_ctx: &offscreen::Gpu,
    renderer: &mut Renderer,
    target: &gpu::TextureView,
    view: &View,
) {
    let offscreen::Gpu { device, queue, .. } = gpu_ctx;
    renderer.set_view(queue, view, placement());
    let mut encoder = device.create_command_encoder(&gpu::CommandEncoderDescriptor {
        label: Some("scale frame"),
    });
    renderer.prepare(device, queue, &mut encoder, view, placement());
    {
        let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("scale pass"),
            color_attachments: &[Some(gpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: gpu::Operations {
                    load: gpu::LoadOp::Clear(gpu::Color {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 1.0,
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
    queue.submit(Some(encoder.finish()));
    device
        .poll(gpu::PollType::wait_indefinitely())
        .expect("the GPU finishes the frame");
}

fn target(device: &gpu::Device) -> gpu::TextureView {
    device
        .create_texture(&gpu::TextureDescriptor {
            label: Some("scale target"),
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
        })
        .create_view(&gpu::TextureViewDescriptor::default())
}

/// The culled upload for the view above, with its apparatus check: the list
/// must be a real workload (hundreds of instances, some blur jobs) and a
/// small fraction of the file, or the test is measuring the wrong thing.
fn visible_list(scene: &Scene) -> canvas::DrawList {
    let list = scene.visible_draw_list(&view(), placement());
    assert!(
        list.instances.len() > 200,
        "the view sees a real slice: {} instances",
        list.instances.len()
    );
    assert!(
        list.instances.len() < scene.len() / 4,
        "culling bounds the upload: {} of {}",
        list.instances.len(),
        scene.len()
    );
    list
}

/// **A pan re-emits nothing.** Uploaded once, the 10k file is panned sixty
/// times: the instance buffer must not be touched again, the blur passes
/// must not re-encode, and every frame's draw stays the visible count.
#[test]
fn a_pan_of_the_10k_file_re_emits_nothing() {
    let gpu_ctx = offscreen::gpu().expect("a GPU");
    let scene = canvas::file::file_of(10_000);
    let list = visible_list(&scene);
    let visible = u32::try_from(list.instances.len()).expect("fits");

    let mut renderer = Renderer::new(&gpu_ctx.device);
    renderer.upload(&gpu_ctx.device, &gpu_ctx.queue, &list);
    let target = target(&gpu_ctx.device);

    let mut panning = view();
    frame(&gpu_ctx, &mut renderer, &target, &panning);
    let first = renderer.stats();
    assert_eq!(first.uploads, 1, "one upload before the first frame");
    assert_eq!(
        first.drawn, visible,
        "the draw is the visible slice, not the 10k file"
    );

    for step in 0u32..60 {
        panning.pan[0] += 7.0;
        panning.pan[1] += f32::from(u8::from(step.is_multiple_of(2))) * 3.0;
        frame(&gpu_ctx, &mut renderer, &target, &panning);
    }
    let after = renderer.stats();
    assert_eq!(
        after.uploads, 1,
        "sixty pans must not touch the instance buffer"
    );
    assert_eq!(
        after.view_writes,
        first.view_writes + 60,
        "a pan is exactly one view-uniform write"
    );
    assert_eq!(
        after.blur_renders, first.blur_renders,
        "the standing blur textures move with the view; a pan re-encodes none"
    );
    assert_eq!(after.drawn, visible, "the draw stays the visible slice");
}

/// **The GPU cost of a panned 10k-file frame, measured, not assumed.**
///
/// No budget exists for this half (`0005-canvas-renderer.md` budgets CPU work
/// to submit), so the percentiles are the deliverable, printed under
/// MEASUREMENT with the device beside them: a number without its machine is
/// not a measurement. The assertion is a sanity cap only, scaled for the
/// software rasteriser CI runs. Run with `--nocapture` for the table.
#[test]
fn the_10k_pan_frame_cost_is_measured_not_assumed() {
    let gpu_ctx = offscreen::gpu().expect("a GPU");
    let scene = canvas::file::file_of(10_000);
    let list = visible_list(&scene);

    let mut renderer = Renderer::new(&gpu_ctx.device);
    renderer.upload(&gpu_ctx.device, &gpu_ctx.queue, &list);
    let target = target(&gpu_ctx.device);

    let mut panning = view();
    for _ in 0..3 {
        // Warm-up: pipeline builds and the first blur encode are one-off
        // costs; the steady state is what a pan frame pays.
        frame(&gpu_ctx, &mut renderer, &target, &panning);
    }
    let mut samples = Vec::new();
    for _ in 0..30 {
        panning.pan[0] += 7.0;
        let start = std::time::Instant::now();
        frame(&gpu_ctx, &mut renderer, &target, &panning);
        samples.push(start.elapsed());
    }
    let cost = canvas::bench::Percentiles::of(&mut samples);
    println!(
        "MEASUREMENT ({}): pan frame over the 10k file, {} visible instances, \
         {} blur jobs, encode+submit+wait, no readback\n\
         p50 {:?} p95 {:?} p99 {:?} worst {:?}",
        gpu_ctx.info,
        list.instances.len(),
        list.blurs.len(),
        cost.p50,
        cost.p95,
        cost.p99,
        cost.worst,
    );
    // Sanity only: the measurement is the deliverable. On hardware a pan
    // frame near 100 ms means the path broke; on lavapipe every pass is CPU
    // work and the cap scales rather than failing the one environment
    // outside a Mac that runs this at all.
    let software = gpu_ctx.info.contains("llvmpipe") || gpu_ctx.info.contains("SwiftShader");
    let cap = Duration::from_millis(if software { 1_500 } else { 100 });
    assert!(
        cost.p95 < cap,
        "a panned 10k frame took p95 {:?} against the {cap:?} sanity cap ({})",
        cost.p95,
        gpu_ctx.info,
    );
}
