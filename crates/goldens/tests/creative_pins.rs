//! Real GPU verification tests for live procedural shader fills (`crates/shaders`)
//! and non-destructive GPU photo grading (`crates/photo`) through `canvas::Renderer`.

use canvas::offscreen::render_full_at_time;
use canvas::{Fit, ImageFill, ImageKey, ImageUpload, Node, Scene, ShaderFill};
use goldens::offscreen;

#[test]
fn mesh_gradient_shader_renders_non_black_and_animates_on_gpu() {
    let gpu = offscreen::gpu().expect("a GPU");

    let spec = canvas::shaders::ShaderSpec::from_preset("mesh_gradient").expect("mesh_gradient");
    let mut scene = Scene::new();
    scene.push(Node {
        rect: [0.0, 0.0, 64.0, 64.0],
        shader: Some(ShaderFill {
            preset_id: spec.preset_gpu_id(),
            params: spec.pack_uniforms(),
        }),
        ..Node::default()
    });

    let bg = [0.0, 0.0, 0.0, 1.0];
    let frame0 =
        render_full_at_time(&gpu, &scene, 64, 64, bg, None, &[], 0.0).expect("render at t=0.0");
    let frame1 =
        render_full_at_time(&gpu, &scene, 64, 64, bg, None, &[], 1.5).expect("render at t=1.5");

    // Must produce bright non-black pixels across the surface.
    let (pixels0, _) = frame0.pixels.as_chunks::<4>();
    let (pixels1, _) = frame1.pixels.as_chunks::<4>();
    let non_black = pixels0
        .iter()
        .filter(|px| px[0] > 10 || px[1] > 10 || px[2] > 10)
        .count();
    assert_eq!(
        non_black,
        64 * 64,
        "every pixel of the 64x64 mesh_gradient should be non-black, got {non_black}"
    );

    // Must have spatial variation (not a flat solid fill).
    let first = pixels0[0];
    let varied = pixels0.iter().any(|px| *px != first);
    assert!(varied, "mesh_gradient must vary spatially across the quad");

    // Advancing the clock must animate the rendered pixels on the GPU.
    let changed = pixels0
        .iter()
        .zip(pixels1.iter())
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        changed > 256,
        "mesh_gradient must animate between t=0.0 and t=1.5 (changed pixels: {changed})"
    );
}

#[test]
fn noir_bw_photo_grade_desaturates_red_image_on_gpu() {
    let gpu = offscreen::gpu().expect("a GPU");

    // Saturated crimson 32x32 RGBA8 image.
    let red_pixel: [u8; 4] = [230, 30, 30, 255];
    let img_bytes: Vec<u8> = red_pixel.repeat(32 * 32);
    let uploads = [ImageUpload {
        key: "creative/red.png",
        width: 32,
        height: 32,
        pixels: &img_bytes,
    }];
    let image_fill = ImageFill {
        key: ImageKey::of("creative/red.png"),
        fit: Fit::Fill,
        position: [0.5, 0.5],
        tile: false,
        opacity: 1.0,
    };

    // Baseline ungraded render.
    let mut ungraded_scene = Scene::new();
    ungraded_scene.push(Node {
        rect: [8.0, 8.0, 32.0, 32.0],
        image: Some(image_fill),
        ..Node::default()
    });
    let ungraded = render_full_at_time(
        &gpu,
        &ungraded_scene,
        48,
        48,
        [0.0, 0.0, 0.0, 1.0],
        None,
        &uploads,
        0.0,
    )
    .expect("ungraded render");

    // Graded render with Noir B&W preset.
    let noir = (canvas::photo::find_preset("noir_bw")
        .expect("noir_bw")
        .grade)();
    let mut graded_scene = Scene::new();
    graded_scene.push(Node {
        rect: [8.0, 8.0, 32.0, 32.0],
        image: Some(image_fill),
        photo_grade: Some(noir.pack_uniforms()),
        ..Node::default()
    });
    let graded = render_full_at_time(
        &gpu,
        &graded_scene,
        48,
        48,
        [0.0, 0.0, 0.0, 1.0],
        None,
        &uploads,
        0.0,
    )
    .expect("graded render");

    // Sample interior pixels (avoiding the 1px border AA ring).
    let mut checked = 0usize;
    let mut lit = 0usize;
    for y in 12..36usize {
        for x in 12..36usize {
            let off = (y * 48 + x) * 4;
            let u = &ungraded.pixels[off..off + 4];
            let g = &graded.pixels[off..off + 4];

            // Ungraded pixel must remain strongly red.
            assert!(
                u[0] > 200 && u[1] < 50 && u[2] < 50,
                "ungraded pixel at ({x},{y}) should be red, got {u:?}"
            );

            // Noir B&W graded pixel must be neutral grayscale (R == G == B within 1 LSB).
            let rg = u8::abs_diff(g[0], g[1]);
            let gb = u8::abs_diff(g[1], g[2]);
            let rb = u8::abs_diff(g[0], g[2]);
            assert!(
                rg <= 1 && gb <= 1 && rb <= 1,
                "noir_bw pixel at ({x},{y}) must be neutral grayscale, got {g:?}"
            );
            if g[0] > 15 {
                lit += 1;
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 24 * 24);
    assert!(
        lit > 400,
        "noir_bw interior should be visible non-black grayscale, lit={lit}"
    );
}
