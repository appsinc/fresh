//! Real GPU verification tests for the vector triangle mesh pass
//! (`crates/canvas/src/vector_mesh.rs`): solid fills with Boolean holes,
//! live animated WGSL shaders on Bezier silhouettes, and clipped strokes.

use canvas::offscreen::{render_full, render_full_at_time};
use canvas::vector::{self, BoolOp, StrokeStyle, VectorPath};
use canvas::{MeshDraw, Scene, ShaderFill};
use goldens::offscreen;

fn pixel_at(img: &canvas::image::Image, x: u32, y: u32) -> [u8; 4] {
    let off = ((y * img.width + x) * 4) as usize;
    [
        img.pixels[off],
        img.pixels[off + 1],
        img.pixels[off + 2],
        img.pixels[off + 3],
    ]
}

#[test]
fn vector_boolean_ring_renders_filled_outer_and_empty_hole_on_gpu() {
    let gpu = offscreen::gpu().expect("a GPU");

    let outer = VectorPath::rect(100.0, 100.0, 0.0);
    let mut inner = VectorPath::rect(40.0, 40.0, 0.0);
    inner.translate(30.0, 30.0);

    let ring = vector::boolean_op(&outer, &inner, BoolOp::Subtract, 0.5);
    let mesh = vector::tessellate_fill(&ring, 0.5);
    assert!(
        !mesh.indices.is_empty(),
        "boolean ring must produce triangles"
    );

    // Mid-tone sRGB fill (51, 153, 230, 255) also verifies exact sRGB encoding.
    let fill = [51.0 / 255.0, 153.0 / 255.0, 230.0 / 255.0, 1.0];
    let mut scene = Scene::new();
    scene.push_mesh(MeshDraw {
        origin: [14.0, 14.0],
        vertices: mesh.vertices,
        indices: mesh.indices,
        fill,
        shader: None,
        clip: None,
    });

    let bg = [0.0, 0.0, 0.0, 1.0];
    let img = render_full(&gpu, &scene, 128, 128, bg, None, &[]).expect("render ring");

    // Four cardinal arms of the ring: outer [14..114]^2 minus inner [44..84]^2.
    let want_fill = [51_u8, 153, 230, 255];
    for (x, y) in [(64, 28), (64, 100), (28, 64), (100, 64)] {
        let got = pixel_at(&img, x, y);
        for ch in 0..4 {
            assert!(
                u8::abs_diff(got[ch], want_fill[ch]) <= 1,
                "ring arm at ({x},{y}) channel {ch}: got {got:?}, want {want_fill:?}"
            );
        }
    }

    // Center hole [50..78]^2 must remain background black.
    for y in 50..78 {
        for x in 50..78 {
            let got = pixel_at(&img, x, y);
            assert_eq!(
                got,
                [0, 0, 0, 255],
                "hole pixel at ({x},{y}) must stay background, got {got:?}"
            );
        }
    }

    // Exterior corners outside [14..114]^2 must remain background black.
    for (x, y) in [(4, 4), (123, 4), (4, 123), (123, 123)] {
        assert_eq!(pixel_at(&img, x, y), [0, 0, 0, 255]);
    }
}

#[test]
fn vector_heart_with_live_aurora_shader_animates_on_gpu() {
    let gpu = offscreen::gpu().expect("a GPU");

    let heart = VectorPath::heart(120.0, 120.0);
    let mesh = vector::tessellate_fill(&heart, 0.5);
    assert!(!mesh.indices.is_empty(), "heart must produce triangles");

    let spec = canvas::shaders::ShaderSpec::from_preset("aurora").expect("aurora");
    let mut scene = Scene::new();
    scene.push_mesh(MeshDraw {
        origin: [4.0, 4.0],
        vertices: mesh.vertices,
        indices: mesh.indices,
        fill: [1.0, 1.0, 1.0, 1.0],
        shader: Some(ShaderFill {
            preset_id: spec.preset_gpu_id(),
            params: spec.pack_uniforms(),
        }),
        clip: None,
    });

    let bg = [0.0, 0.0, 0.0, 0.0];
    let frame0 =
        render_full_at_time(&gpu, &scene, 128, 128, bg, None, &[], 0.0).expect("render t=0.0");
    let frame1 =
        render_full_at_time(&gpu, &scene, 128, 128, bg, None, &[], 1.5).expect("render t=1.5");

    // Exterior corners outside the heart silhouette stay transparent.
    for (x, y) in [(2, 2), (125, 2), (2, 125), (125, 125)] {
        assert_eq!(
            pixel_at(&frame0, x, y),
            [0, 0, 0, 0],
            "exterior corner ({x},{y}) must remain transparent"
        );
        assert_eq!(
            pixel_at(&frame1, x, y),
            [0, 0, 0, 0],
            "exterior corner ({x},{y}) at t=1.5 must remain transparent"
        );
    }

    // Interior heart core [44..84] x [44..80] must be opaque, non-black,
    // spatially varied, and animate between t=0.0 and t=1.5.
    let mut non_black = 0usize;
    let mut changed = 0usize;
    let mut first = None;
    let mut varied = false;
    for y in 44..80 {
        for x in 44..84 {
            let p0 = pixel_at(&frame0, x, y);
            let p1 = pixel_at(&frame1, x, y);
            assert_eq!(p0[3], 255, "heart interior ({x},{y}) should be opaque");
            if p0[0] > 10 || p0[1] > 10 || p0[2] > 10 {
                non_black += 1;
            }
            if let Some(prev) = first {
                if prev != p0 {
                    varied = true;
                }
            } else {
                first = Some(p0);
            }
            if p0 != p1 {
                changed += 1;
            }
        }
    }
    let total = 40 * 36;
    assert_eq!(
        non_black, total,
        "every pixel in heart interior should be non-black, got {non_black}/{total}"
    );
    assert!(varied, "aurora shader inside heart must vary spatially");
    assert!(
        changed > 200,
        "aurora shader inside heart must animate between t=0.0 and t=1.5 (changed: {changed})"
    );
}

#[test]
fn vector_mesh_respects_canvas_scissor_clip_on_gpu() {
    let gpu = offscreen::gpu().expect("a GPU");

    let wave = VectorPath::wave(100.0, 40.0);
    let style = StrokeStyle {
        width: 10.0,
        ..StrokeStyle::default()
    };
    let mesh = vector::tessellate_stroke(&wave, &style, 0.5);
    assert!(!mesh.indices.is_empty());

    let mut scene = Scene::new();
    scene.push_mesh(MeshDraw {
        origin: [10.0, 20.0],
        vertices: mesh.vertices,
        indices: mesh.indices,
        fill: [0.95, 0.4, 0.1, 1.0],
        shader: None,
        // Clip strictly to the left half [0..60].
        clip: Some([0.0, 0.0, 60.0, 80.0]),
    });

    let img = render_full(&gpu, &scene, 120, 80, [0.0, 0.0, 0.0, 1.0], None, &[])
        .expect("render clipped stroke");

    let mut left_lit = 0usize;
    let mut right_lit = 0usize;
    for y in 0..80 {
        for x in 0..120 {
            let p = pixel_at(&img, x, y);
            let is_lit = p[0] > 10 || p[1] > 10 || p[2] > 10;
            if is_lit {
                if x < 60 {
                    left_lit += 1;
                } else if x > 61 {
                    right_lit += 1;
                }
            }
        }
    }
    assert!(
        left_lit > 100,
        "unclipped left half should contain stroke pixels, got {left_lit}"
    );
    assert_eq!(
        right_lit, 0,
        "clipped right half must have zero stroke pixels, got {right_lit}"
    );
}
