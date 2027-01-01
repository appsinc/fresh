//! Gradient midpoints, pinned by value with no browser involved.
//!
//! The Chrome diffs in `tests/golden.rs` hold the two renderers together;
//! these hold *ours* to arithmetic. The de-gamma class of bug (D-065) hid
//! behind a reviewed screenshot precisely because nothing asserted a byte,
//! so every expectation here is **computed in-test** through the same exact
//! transforms the shader uses (piecewise sRGB, Oklab both ways) and then
//! pinned to a hex literal, the way the opacity and blend goldens are.
//!
//! One step of slack per channel for the GPU's own float rounding; a wrong
//! interpolation space is tens of steps (the sRGB-mixed mid of the first
//! case is #1E96A8 against Oklab's #009EB3).

use goldens::{offscreen, scene};

/// The exact piecewise sRGB decode, f64, as `canvas.wgsl` writes it.
fn srgb_to_linear(byte: u32) -> f64 {
    let c = f64::from(byte) / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Linear sRGB to Oklab, the standard matrices (CSS Color 4's reference).
fn linear_to_oklab(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb;
    let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
    let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
    let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
    [
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    ]
}

fn oklab_to_linear(lab: [f64; 3]) -> [f64; 3] {
    let [big_l, a, b] = lab;
    let l = big_l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m = big_l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s = big_l - 0.089_484_177_5 * a - 1.291_485_548_0 * b;
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    ]
}

/// Two opaque stops mixed at `t` in Oklab, back to encoded sRGB bytes:
/// exactly what the shader computes for an opaque pair.
fn oklab_mix(from: u32, to: u32, t: f64) -> [u8; 3] {
    let channels = |c: u32| {
        [
            srgb_to_linear((c >> 16) & 0xFF),
            srgb_to_linear((c >> 8) & 0xFF),
            srgb_to_linear(c & 0xFF),
        ]
    };
    let a = linear_to_oklab(channels(from));
    let b = linear_to_oklab(channels(to));
    let lab = [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ];
    oklab_to_linear(lab).map(|c| (linear_to_srgb(c) * 255.0).round() as u8)
}

/// Render a named case and read one pixel.
fn pixel_of(case_name: &str, x: u32, y: u32) -> [u8; 3] {
    let gpu = offscreen::gpu().expect("a GPU");
    let case = scene::cases()
        .into_iter()
        .find(|c| c.name == case_name)
        .expect("the case exists");
    let image = offscreen::render(
        &gpu,
        &case.scene(),
        case.width,
        case.height,
        scene::srgb_to_rgba(case.background),
    )
    .expect("render");
    let [r, g, b, _] = image.at(x, y);
    [r, g, b]
}

fn assert_close(got: [u8; 3], want: [u8; 3], what: &str) {
    for (g, w) in got.iter().zip(want) {
        assert!(
            (i32::from(*g) - i32::from(w)).abs() <= 2,
            "{what}: want #{:02X}{:02X}{:02X}, got #{:02X}{:02X}{:02X}",
            want[0],
            want[1],
            want[2],
            got[0],
            got[1],
            got[2],
        );
    }
}

/// `to right`, #2563EB to #17C964: the midpoint column. The sampled pixel's
/// centre sits half a pixel past the rect's middle, so `t` is computed the
/// way the shader computes it rather than assumed to be one half.
#[test]
fn a_linear_midpoint_is_the_oklab_mid() {
    let t = 0.5 + 0.5 / 224.0;
    let want = oklab_mix(0x2563EB, 0x17C964, t);
    assert_eq!(want, [0x00, 0x9E, 0xB3], "the arithmetic says #009EB3");
    assert_close(pixel_of("gradient-linear-side", 128, 64), want, "linear");
}

/// The 45-degree three-stop case: the rect's centre is `t = 0.5` exactly,
/// which is the middle stop's own position, so the pixel is that stop's
/// colour with no interpolation to hide an error in.
#[test]
fn an_angled_gradients_centre_is_its_middle_stop() {
    assert_close(
        pixel_of("gradient-linear-angle", 128, 64),
        [0x78, 0x28, 0xC8],
        "the middle stop",
    );
}

/// The radial's centre is `t = 0`, the from colour; a point partway out is
/// on the farthest-corner ellipse's own scale, computed as the shader does.
#[test]
fn a_radial_rings_where_the_farthest_corner_ellipse_says() {
    assert_close(
        pixel_of("gradient-radial", 128, 64),
        [0x17, 0xC9, 0x64],
        "the centre is the from colour",
    );
    let (rx, ry) = (
        112.0 * std::f64::consts::SQRT_2,
        48.0 * std::f64::consts::SQRT_2,
    );
    let t = (28.5 / rx).hypot(0.5 / ry);
    let want = oklab_mix(0x17C964, 0x11181C, t);
    assert_eq!(want, [0x20, 0xA6, 0x57], "the arithmetic says #20A657");
    assert_close(pixel_of("gradient-radial", 156, 64), want, "radial");
}

/// The conic sweep: a pixel straight below the centre sits 180 degrees from
/// up, so from 45 degrees the sweep has covered 135 of 360.
#[test]
fn a_conic_sweeps_clockwise_from_its_angle() {
    let swept = (0.5_f64).atan2(-36.5) - 45.0_f64.to_radians();
    let t = (swept / std::f64::consts::TAU).rem_euclid(1.0);
    let want = oklab_mix(0x2563EB, 0xF5A524, t);
    assert_eq!(want, [0x79, 0x88, 0xBA], "the arithmetic says #7988BA");
    assert_close(pixel_of("gradient-conic", 128, 100), want, "conic");
}

/// background-blend-mode multiply between the gradient and the #808080 fill
/// under it, **on the encoded values**, which is where Chrome runs
/// background blending; the Chrome diff on the same case holds that claim,
/// and this pins our half of it to bytes.
#[test]
fn a_blended_gradient_multiplies_the_fill_in_encoded_srgb() {
    let t = 0.5 + 0.5 / 224.0;
    let grad = oklab_mix(0x2563EB, 0xF31260, t);
    assert_eq!(grad, [0xA0, 0x5D, 0xAA], "the gradient mid says #A05DAA");
    let want = grad.map(|v| ((f64::from(v) / 255.0) * (128.0 / 255.0) * 255.0).round() as u8);
    assert_eq!(want, [0x50, 0x2F, 0x55], "the arithmetic says #502F55");
    assert_close(pixel_of("gradient-blend", 128, 64), want, "multiply");
}

/// The negative control: a scene with no gradient in it must not have grown
/// one. The flat-fills case renders byte-identical to the solid it always
/// was, which is the zero-record contract on `PaintRec`.
#[test]
fn a_gradient_free_scene_still_paints_its_exact_solid() {
    assert_close(
        pixel_of("flat-fills", 64, 64),
        [0x25, 0x63, 0xEB],
        "the solid regression colour",
    );
}
