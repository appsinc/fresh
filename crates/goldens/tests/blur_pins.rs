//! The blur pins Chrome cannot judge, asserted by value.
//!
//! The Chrome-diffed blur cases live in `goldens::scene::cases` and keep
//! every composite at alpha 0 or 1, because our target blends translucency
//! in linear light where Chrome blends encoded bytes (the recorded split
//! the opacity and blend pins in `golden.rs` document). What lives here is
//! the other half: the translucent falloff a layer blur writes around a
//! box, and the glassy translucent fill over a blurred backdrop, both
//! computed through the exact discrete kernel the shader runs, so a drift
//! in sigma, in the kernel, in the premultiply or in the composite space
//! fails a byte-level assertion instead of hiding inside a Chrome
//! tolerance. No browser is involved, so these fail on any machine with a
//! GPU, including CI.

use goldens::{offscreen, scene};

/// The shader's blur math, ported to f64 for computing expectations.
///
/// **The same discretisation, deliberately**: integer-offset taps out to
/// `ceil(3 sigma)`, weights `exp(-i^2 / 2 sigma^2)` normalised over the
/// kernel, exactly `blur.wgsl`'s loop at LOD 1, so the expectation is exact
/// up to the offscreen textures' 8-bit quantisation.
mod blur_math {
    /// The blurred coverage of the half-plane `t >= left` sampled at texel
    /// `t`: the horizontal pass alone, because the probes sit on the box's
    /// midline where the vertical pass sums a fully covered window and the
    /// normalised kernel is the identity.
    pub(crate) fn edge_coverage(t: i64, left: i64, right: i64, sigma: f64) -> f64 {
        let radius = (3.0 * sigma).ceil() as i64;
        let mut sum = 0.0;
        let mut weight = 0.0;
        for i in -radius..=radius {
            let w = (-((i * i) as f64) / (2.0 * sigma * sigma)).exp();
            let at = t + i;
            if at >= left && at < right {
                sum += w;
            }
            weight += w;
        }
        sum / weight
    }

    pub(crate) fn srgb_to_linear(c: f64) -> f64 {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    pub(crate) fn linear_to_srgb(c: f64) -> f64 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    }
}

/// The falloff band of a layer blur, pinned byte by byte.
///
/// A solid `#F31260` box blurred at sigma 8 over white: the probes walk
/// across its left edge on the midline. The expectation is the discrete
/// kernel's coverage `a`, the colour recovered unmixed (premultiplied blur
/// of a solid is the solid), and the composite **in linear light**:
/// `enc(a * lin(ch) + (1 - a))`. Chrome would land on the encoded blend
/// `a * ch + (1 - a) * 255` instead, 20-odd steps away mid-band, which is
/// exactly why this is a pin and not a Chrome diff.
///
/// A halved sigma convention (treating `filter: blur()`'s parameter as a
/// box-shadow radius) moves the alpha at the two-sigma probes by enough to
/// fail every tolerance here; this is the test that owns that mistake.
#[test]
fn a_layer_blurred_edge_falls_off_by_the_discrete_kernel_in_linear_light() {
    let gpu = offscreen::gpu().expect("a GPU");
    const SIGMA: f64 = 8.0;
    // The rect: x 96..160, y 32..96. Region origin lands on integers, so
    // texel t covers canvas [72 + t, 73 + t) and pixel x samples texel
    // x - 72 exactly: no resampling blurs the expectation.
    let case = scene::Case {
        name: "blur-pin-edge",
        width: 256,
        height: 128,
        background: 0xFFFFFF,
        rects: vec![blurred_rect()],
    };
    let image = offscreen::render(
        &gpu,
        &case.scene(),
        case.width,
        case.height,
        scene::srgb_to_rgba(case.background),
    )
    .expect("render");

    let fill = [0xF3, 0x12, 0x60];
    // Probes across the left edge at x = 96, on the midline y = 64 where
    // the vertical pass is the identity. Interior and exterior ends pin
    // the resting values; the mid-band points pin the profile.
    for x in [76_u32, 88, 92, 96, 100, 104, 116, 128] {
        // Texel index for pixel x, then coverage of the box's x-span
        // 96..160 expressed in texels (24..88 within the region).
        let a = blur_math::edge_coverage(i64::from(x) - 72, 24, 88, SIGMA);
        let expect: Vec<f64> = fill
            .iter()
            .map(|ch| {
                let lin = blur_math::srgb_to_linear(f64::from(*ch) / 255.0);
                255.0 * blur_math::linear_to_srgb(a * lin + (1.0 - a))
            })
            .collect();
        let [r, g, b, _] = image.at(x, 64);
        for (got, want) in [r, g, b].into_iter().zip(&expect) {
            // Two 8-bit stores (the region render and the blurred texture)
            // plus GPU float rounding: three steps of slack. A wrong sigma
            // or a wrong composite space is tens of steps at the mid-band.
            assert!(
                (f64::from(got) - want).abs() <= 3.0,
                "at x={x}: got {got}, want {want:.1} (alpha {a:.4}); \
                 the falloff left the discrete kernel's profile",
            );
        }
    }
}

fn blurred_rect() -> scene::Rect {
    scene::Rect::solid(96.0, 32.0, 64.0, 64.0, 0xF31260).blurred(8.0)
}

/// Frosted glass with a real fill: the backdrop blurs to a known colour and
/// the translucent white composites over it in linear light.
///
/// The pane's centre samples a backdrop that is uniformly `#17C964` for
/// more than three sigma in every direction, so the blurred patch is the
/// backdrop colour exactly and what is pinned is the glass itself:
/// `enc(0.3 + 0.7 * lin(ch))`, which lands on **#96DBA8**. Chrome's
/// encoded-byte composite would land on #5DD993; the gap is the recorded
/// linear-light split, pinned here so it never drifts silently.
#[test]
fn glass_over_a_blurred_backdrop_composites_in_linear_light() {
    let gpu = offscreen::gpu().expect("a GPU");
    let case = scene::Case {
        name: "blur-pin-glass",
        width: 256,
        height: 128,
        background: 0xFFFFFF,
        rects: vec![
            scene::Rect::solid(0.0, 0.0, 256.0, 128.0, 0x17C964),
            scene::Rect::solid(64.0, 32.0, 128.0, 64.0, 0xFFFFFF)
                .faded(0.3)
                .backdrop_blurred(4.0),
        ],
    };
    let image = offscreen::render(
        &gpu,
        &case.scene(),
        case.width,
        case.height,
        scene::srgb_to_rgba(case.background),
    )
    .expect("render");

    let [r, g, b, _] = image.at(128, 64);
    let want: Vec<f64> = [0x17_u32, 0xC9, 0x64]
        .into_iter()
        .map(|ch| {
            let lin = blur_math::srgb_to_linear(f64::from(ch) / 255.0);
            255.0 * blur_math::linear_to_srgb(0.3 + 0.7 * lin)
        })
        .collect();
    assert_eq!(
        want.iter().map(|w| w.round() as u8).collect::<Vec<_>>(),
        vec![0x96, 0xDB, 0xA8],
        "the arithmetic itself says #96DBA8",
    );
    for (got, want) in [r, g, b].into_iter().zip(&want) {
        assert!(
            (f64::from(got) - want).abs() <= 3.0,
            "glass centre: got #{r:02X}{g:02X}{b:02X}, want #96DBA8",
        );
    }
}

/// The negative control: the blur really ran. A sharp copy of the pinned
/// edge scene has a hard edge at x = 96; the blurred render must not.
#[test]
fn the_blur_actually_moved_the_edge() {
    let gpu = offscreen::gpu().expect("a GPU");
    let sharp_case = scene::Case {
        name: "blur-pin-sharp",
        width: 256,
        height: 128,
        background: 0xFFFFFF,
        rects: vec![scene::Rect::solid(96.0, 32.0, 64.0, 64.0, 0xF31260)],
    };
    let sharp = offscreen::render(
        &gpu,
        &sharp_case.scene(),
        256,
        128,
        scene::srgb_to_rgba(0xFFFFFF),
    )
    .expect("render");
    let blurred_case = scene::Case {
        name: "blur-pin-soft",
        width: 256,
        height: 128,
        background: 0xFFFFFF,
        rects: vec![blurred_rect()],
    };
    let soft = offscreen::render(
        &gpu,
        &blurred_case.scene(),
        256,
        128,
        scene::srgb_to_rgba(0xFFFFFF),
    )
    .expect("render");
    // One pixel outside the sharp edge: white when sharp, tinted when soft.
    let [r, ..] = sharp.at(92, 64);
    assert_eq!(r, 0xFF, "the sharp control is white outside the box");
    let [r, g, b, _] = soft.at(92, 64);
    assert!(
        r < 0xFF && g < 0xF0 && b < 0xF8,
        "the falloff reaches past the box: got #{r:02X}{g:02X}{b:02X}",
    );
    // And the interior well past three sigma is still the solid fill.
    let [r, g, b, _] = soft.at(128, 64);
    assert_eq!(
        [r, g, b],
        [0xF3, 0x12, 0x60],
        "the interior is untouched, so the kernel is normalised",
    );
}

/// The cost of the blur passes, measured, not budgeted.
///
/// The todo (`0043-paint-in-full.md`) asks for the two-pass cost against
/// the input-to-photon budget **recorded as a measurement, not a target**,
/// and no spec budget exists for blur yet, so this prints percentiles and
/// asserts only sanity. The measured quantity is whole offscreen frames
/// (encode, submit, wait, read back) for the same 48-node scene sharp and
/// with sixteen sigma-8 blur jobs; the readback is identical on both
/// sides, so the difference between the two medians is what sixteen jobs'
/// forty-eight passes cost on this machine. Run with `--nocapture` for
/// the table.
#[test]
fn the_blur_passes_cost_is_measured_not_assumed() {
    let gpu = offscreen::gpu().expect("a GPU");
    let scene_with = |blurred: usize| {
        let mut rects = Vec::new();
        for i in 0..48_usize {
            #[allow(clippy::cast_precision_loss)]
            let (col, row) = ((i % 8) as f32, (i / 8) as f32);
            let mut rect = scene::Rect::solid(
                col * 90.0 + 8.0,
                row * 70.0 + 8.0,
                74.0,
                54.0,
                if i % 2 == 0 { 0x2563EB } else { 0x17C964 },
            );
            rect.radii = [8.0; 4];
            if i < blurred {
                rect = if i % 2 == 0 {
                    rect.blurred(8.0)
                } else {
                    rect.backdrop_blurred(8.0)
                };
            }
            rects.push(rect);
        }
        scene::Case {
            name: "blur-cost",
            width: 728,
            height: 428,
            background: 0xFFFFFF,
            rects,
        }
    };
    let time = |case: &scene::Case| {
        let mut samples = Vec::new();
        for _ in 0..3 {
            // Warm-up: pipeline builds and shader compiles are first-frame
            // costs and the steady state is what a frame pays.
            let _ = offscreen::render(&gpu, &case.scene(), case.width, case.height, [1.0; 4]);
        }
        for _ in 0..30 {
            let start = std::time::Instant::now();
            let image = offscreen::render(&gpu, &case.scene(), case.width, case.height, [1.0; 4])
                .expect("render");
            std::hint::black_box(image);
            samples.push(start.elapsed());
        }
        canvas::bench::Percentiles::of(&mut samples)
    };
    let sharp = time(&scene_with(0));
    let blurred = time(&scene_with(16));
    println!(
        "MEASUREMENT ({}): offscreen frame with readback, 48 nodes\n\
         sharp: p50 {:?} p95 {:?}\n\
         16 blurs (sigma 8): p50 {:?} p95 {:?}\n\
         blur cost at p50: {:?}",
        gpu.info,
        sharp.p50,
        sharp.p95,
        blurred.p50,
        blurred.p95,
        blurred.p50.saturating_sub(sharp.p50),
    );
    // Sanity only: the measurement is the deliverable. On hardware, a
    // quarter-second frame means the offscreen path broke; on a software
    // rasteriser (CI runs lavapipe) every pass is CPU work and 16 blur
    // jobs legitimately cost half a second, so the cap scales rather than
    // failing the one environment outside a Mac that runs this at all.
    let software = gpu.info.contains("llvmpipe") || gpu.info.contains("SwiftShader");
    let cap = std::time::Duration::from_millis(if software { 2000 } else { 250 });
    assert!(
        blurred.p50 < cap,
        "a blurred frame took {:?} against the {cap:?} sanity cap ({})",
        blurred.p50,
        gpu.info,
    );
}
