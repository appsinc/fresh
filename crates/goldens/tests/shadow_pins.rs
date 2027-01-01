//! The shadow pins Chrome cannot judge, asserted by value.
//!
//! Split from `golden.rs` at the 800-line cap. The Chrome-diffed shadow
//! cases live in `goldens::scene::cases` and run with every other golden;
//! what lives here is the other half the measurements demanded: the wide
//! translucent falloff (the blend unit composites in linear light, Chrome
//! in sRGB bytes, a measured 25-step gap at the edge-falloff centre), the
//! aggressive inset corner (the analytic approximation's worst spot), and
//! the de-gamma class pin through the exact sRGB transfer. No browser is
//! involved, so these fail on any machine with a GPU, including CI.

use goldens::{offscreen, scene};

/// The shader's shadow math, ported to f64 for computing expectations.
///
/// **The same approximation, deliberately**: the erf polynomial, the 0.35
/// sigma floor and the eight midpoint samples all match `canvas.wgsl`, so a
/// probe expectation is exact up to GPU float rounding and a drift in either
/// copy fails a byte-level assertion instead of hiding inside a tolerance.
mod shadow_math {
    pub(crate) fn gaussian(x: f64, sigma: f64) -> f64 {
        let pi = core::f64::consts::PI;
        (-(x * x) / (2.0 * sigma * sigma)).exp() / ((2.0 * pi).sqrt() * sigma)
    }

    pub(crate) fn erf(x: f64) -> f64 {
        let s = x.signum();
        let a = x.abs();
        let mut r = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
        r *= r;
        s - s / (r * r)
    }

    fn row(x: f64, y: f64, sigma: f64, corner: f64, half: [f64; 2]) -> f64 {
        let delta = (half[1] - corner - y.abs()).min(0.0);
        let curved = half[0] - corner + (corner * corner - delta * delta).max(0.0).sqrt();
        let scale = 0.5_f64.sqrt() / sigma;
        let lo = 0.5 + 0.5 * erf((x - curved) * scale);
        let hi = 0.5 + 0.5 * erf((x + curved) * scale);
        hi - lo
    }

    /// Blurred coverage of a rounded box centred at the origin.
    pub(crate) fn mask(point: [f64; 2], half: [f64; 2], sigma: f64, corner: f64) -> f64 {
        let corner = corner.min(half[0].min(half[1]));
        let s = sigma.max(0.35);
        let low = point[1] - half[1];
        let high = point[1] + half[1];
        let start = (-3.0 * s).clamp(low, high);
        let end = (3.0 * s).clamp(low, high);
        let step = (end - start) / 8.0;
        let mut y = start + step * 0.5;
        let mut value = 0.0;
        for _ in 0..8 {
            value += row(point[0], point[1] - y, s, corner, half) * gaussian(y, s) * step;
            y += step;
        }
        value.clamp(0.0, 1.0)
    }

    /// The exact piecewise sRGB transfer, encoding direction.
    pub(crate) fn encode(l: f64) -> f64 {
        if l <= 0.003_130_8 {
            l * 12.92
        } else {
            1.055 * l.powf(1.0 / 2.4) - 0.055
        }
    }
}

/// A black half-alpha drop shadow lands on the computed hex: the de-gamma
/// class of pin, with no browser involved, so it fails on any machine with a
/// GPU including CI.
///
/// The expectation goes through the **exact** sRGB transfer: the shadow quad
/// hands the blend unit linear light, the unit composites there (that is
/// where an `Rgba8UnormSrgb` target blends), and the hardware re-encodes on
/// write. A shader that encoded twice or not at all lands tens of steps away.
#[test]
fn a_black_half_alpha_shadow_lands_on_the_computed_hex() {
    let gpu = offscreen::gpu().expect("a GPU");

    // One bare quad, no node over it: blur 8 (sigma 4), no offset, no
    // spread, on a 96 by 96 box whose centre the falloff has long left.
    let mut scene = canvas::Scene::new();
    scene.push(canvas::shadow::quad(
        [64.0, 32.0, 96.0, 96.0],
        [0.0; 4],
        0.0,
        [0.0, 0.0],
        8.0,
        0.0,
        [0.0, 0.0, 0.0, 0.5],
        None,
    ));
    let image =
        offscreen::render(&gpu, &scene, 256, 160, scene::srgb_to_rgba(0xFFFFFF)).expect("render");

    // The same math as the shader, at the probed fragment's own centre.
    let expect_at = |px: u32, py: u32| -> u8 {
        let local = [f64::from(px) + 0.5 - 112.0, f64::from(py) + 0.5 - 80.0];
        let mask = shadow_math::mask(local, [48.0, 48.0], 4.0, 0.0);
        let sa = 0.5 * mask;
        // Black over white, source-over in linear light, re-encoded.
        let level = shadow_math::encode(1.0 - sa) * 255.0;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            level.round() as u8
        }
    };

    // Deep inside the box: the eight-sample integral deliberately loses the
    // Gaussian's tails past three sigma, so the computed mask here is 0.997
    // and not 1.0: asserting the approximation we ship, not an ideal.
    let centre = expect_at(112, 80);
    let [r, g, b, _] = image.at(112, 80);
    assert!(
        r == g && g == b && u16::from(r).abs_diff(u16::from(centre)) <= 1,
        "the umbra centre must land on the computed #{centre:02X}{centre:02X}{centre:02X}, \
         got #{r:02X}{g:02X}{b:02X}",
    );

    // The centre of the shadow edge falloff: half coverage, which is where a
    // sigma convention off by two is at its most visible.
    let edge = expect_at(64, 80);
    let [r, _, _, _] = image.at(64, 80);
    assert!(
        u16::from(r).abs_diff(u16::from(edge)) <= 1,
        "the edge-centre falloff must land on the computed {edge}, got {r}",
    );

    // Past three sigma the quad ends and the background is untouched.
    let [r, g, b, _] = image.at(20, 80);
    assert_eq!([r, g, b], [0xFF, 0xFF, 0xFF], "the clear stays clear");
}

/// The wide, translucent shadow real documents cast, pinned by value.
///
/// This is the shape the Chrome-diffed cases deliberately avoid: the blend
/// unit composites in linear light while a browser composites in sRGB bytes,
/// and over a wide translucent falloff that difference is most of the image.
/// Measured at the edge-falloff centre below: ours lands on 234 while
/// Chrome's sRGB-space arithmetic gives 209, a 25-step compositing-space
/// gap that no tolerance should be widened to swallow. So the browser does
/// not judge this case; the pin is our own documented pipeline, computed
/// through the exact transfer.
///
/// At that probe the coverage is one half for the true Gaussian **and** for
/// the shipped approximation alike: the erf is odd about a straight edge, so
/// the mid-falloff expectation is the same math a browser's Gaussian gives,
/// which is what makes this a pin on the convention rather than on our own
/// bugs agreeing with themselves.
#[test]
fn a_wide_translucent_shadow_is_pinned_by_value() {
    let gpu = offscreen::gpu().expect("a GPU");

    // Tailwind-shaped: blur 24 (sigma 12), 35% black, a 128 by 96 box.
    let mut scene = canvas::Scene::new();
    scene.push(canvas::shadow::quad(
        [64.0, 48.0, 128.0, 96.0],
        [0.0; 4],
        0.0,
        [0.0, 0.0],
        24.0,
        0.0,
        [0.0, 0.0, 0.0, 0.35],
        None,
    ));
    let image =
        offscreen::render(&gpu, &scene, 256, 192, scene::srgb_to_rgba(0xFFFFFF)).expect("render");

    let expect_at = |px: u32, py: u32| -> u8 {
        let local = [f64::from(px) + 0.5 - 128.0, f64::from(py) + 0.5 - 96.0];
        let mask = shadow_math::mask(local, [64.0, 48.0], 12.0, 0.0);
        let level = shadow_math::encode(1.0 - 0.35 * mask) * 255.0;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            level.round() as u8
        }
    };

    for (px, py, what) in [
        (128, 96, "the umbra centre"),
        (64, 96, "the edge-falloff centre"),
        (128, 48, "the top edge-falloff centre"),
        (24, 96, "the deep penumbra"),
    ] {
        let want = expect_at(px, py);
        let [r, g, b, _] = image.at(px, py);
        assert!(
            r == g && g == b && u16::from(r).abs_diff(u16::from(want)) <= 1,
            "{what} must land on the computed {want}, got {r} at ({px}, {py})",
        );
    }
}

/// The inset shape too aggressive for the Chrome bar, pinned by value.
///
/// Radius 24 with spread and offset is where the analytic corner
/// approximation diverges most from a true Gaussian (the measured Chrome
/// diff was 4.1% of pixels, almost all at the corners), so the browser does
/// not judge it; the shader's own documented math does. Unlike the drop
/// quads there is no compositing-space caveat here: the layer composites
/// over the fill in sRGB values inside the shader, and over an opaque fill
/// the hardware's encode and decode cancel, so the expectation is plain
/// sRGB arithmetic.
#[test]
fn an_offset_spread_inset_shadow_is_pinned_by_value() {
    let gpu = offscreen::gpu().expect("a GPU");

    let case = scene::Case {
        name: "inset-pinned",
        width: 256,
        height: 128,
        background: 0xFFFFFF,
        rects: vec![
            scene::Rect::solid(80.0, 16.0, 96.0, 96.0, 0xFAFAFA)
                .rounded(24.0)
                .inset_shadowed(scene::Drop {
                    dx: 4.0,
                    dy: 4.0,
                    blur: 8.0,
                    spread: 2.0,
                    colour: 0x2563EB,
                    alpha: 0.6,
                }),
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

    // The shader's inner-shadow arithmetic, in sRGB values: the hole is the
    // box inset by the spread with its radii reduced to match, shifted by
    // the offset, and the layer tints what the blurred hole does not cover.
    let expect_at = |px: u32, py: u32| -> [u8; 3] {
        let local = [f64::from(px) + 0.5 - 128.0, f64::from(py) + 0.5 - 64.0];
        let covered = shadow_math::mask([local[0] - 4.0, local[1] - 4.0], [46.0, 46.0], 4.0, 22.0);
        let sa = 0.6 * (1.0 - covered);
        let fill = [250.0, 250.0, 250.0];
        let tint = [f64::from(0x25), f64::from(0x63), f64::from(0xEB)];
        let mut out = [0u8; 3];
        for (at, slot) in out.iter_mut().enumerate() {
            let level = tint[at] * sa + fill[at] * (1.0 - sa);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                *slot = level.round() as u8;
            }
        }
        out
    };

    for (px, py, what) in [
        (128, 64, "the centre, past the falloff"),
        (128, 20, "the top band, where the offset shades hardest"),
        (86, 64, "the left edge falloff"),
        (170, 100, "the bottom-right, which the offset relieves"),
    ] {
        let want = expect_at(px, py);
        let [r, g, b, _] = image.at(px, py);
        let worst = [r, g, b]
            .iter()
            .zip(want)
            .map(|(got, want)| u16::from(*got).abs_diff(u16::from(want)))
            .max()
            .unwrap_or(0);
        assert!(
            worst <= 1,
            "{what} must land on the computed {want:?}, got [{r}, {g}, {b}] at ({px}, {py})",
        );
    }
}
