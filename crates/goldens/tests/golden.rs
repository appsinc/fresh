//! The exact path, pixel-diffed against real Chrome.
//!
//! `AGENTS.md` has required this of `crates/canvas` since round one and that
//! crate had no test directory at all. What it costs not to have is already
//! recorded: the shader de-gammaed every fill for a week — `#2563EB` reached
//! the screen as `#0420D5` — behind passing tests and a reviewed screenshot.
//!
//! These fail loudly when Chrome is missing rather than skipping, for the same
//! reason the rest of the suite does: a skipped test reads like a passing one.
//! Set `CHROME` to point at a binary if it is somewhere unusual.
//!
//! On failure the three images are written to `target/goldens/<case>/` —
//! `canvas.png`, `chrome.png` and `diff.png` — because "golden mismatch" with
//! no picture is a worse message than the pictures themselves.

use canvas::Blend;
use goldens::image::{Image, compare};
use goldens::{chrome, offscreen, scene};

/// How far one channel may drift between our renderer and Chrome.
///
/// **Two steps, for rounding at edges**, now that the shader decodes with
/// the exact piecewise sRGB transform (`0038-srgb-exact`). It was 9 while
/// the decode was `pow(2.2)`, with the divergence predicted to the byte;
/// that reason is gone, and a tolerance that outlives its reason becomes a
/// place for the next bug to hide.
const TOLERANCE: u8 = 2;

/// The share of pixels allowed to differ by more than [`TOLERANCE`].
///
/// Edges are a small fraction of these cases, and a rounded corner is the only
/// place the two renderers legitimately disagree.
const MAX_DIFFERING: f64 = 0.04;

fn artifact_dir(case: &str) -> std::path::PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("the crate sits two levels under the root")
        .join("target/goldens")
        .join(case);
    std::fs::create_dir_all(&dir).expect("artifact dir");
    dir
}

#[test]
fn the_canvas_paints_what_a_browser_paints() {
    let binary = chrome::find().expect(
        "these tests need real Chrome — install it, or set CHROME to its path. \
         A golden suite that skips is a golden suite that passes while wrong.",
    );
    let gpu = offscreen::gpu().expect("a GPU");

    let mut failures = Vec::new();
    for case in scene::cases() {
        let dir = artifact_dir(case.name);

        let ours = offscreen::render(
            &gpu,
            &case.scene(),
            case.width,
            case.height,
            scene::srgb_to_rgba(case.background),
        )
        .unwrap_or_else(|e| panic!("rendering {}: {e}", case.name));

        let theirs = chrome::render(&binary, &case.html(), case.width, case.height, &dir)
            .unwrap_or_else(|e| panic!("chrome rendering {}: {e}", case.name));

        let difference = compare(&ours, &theirs, TOLERANCE);
        let total = f64::from(case.width) * f64::from(case.height);
        let share = difference.differing as f64 / total;

        if share > MAX_DIFFERING {
            ours.write_png(&dir.join("canvas.png")).expect("write ours");
            theirs
                .write_png(&dir.join("chrome.png"))
                .expect("write theirs");
            difference
                .map
                .write_png(&dir.join("diff.png"))
                .expect("write diff");
            let (x, y) = difference.worst_at;
            let (a, b) = difference.worst_pair;
            failures.push(format!(
                "{}: {:.1}% of pixels differ (max {:.0}%). \
                 Worst at ({x}, {y}): canvas {a:?} vs chrome {b:?}, \
                 off by {} on one channel.\n    images: {}",
                case.name,
                share * 100.0,
                MAX_DIFFERING * 100.0,
                difference.worst_channel,
                dir.display(),
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "the canvas and the browser disagree.\n  gpu: {}\n  chrome: {}\n\n{}",
        gpu.info,
        chrome::version(&binary),
        failures.join("\n\n"),
    );
}

#[test]
fn a_flat_fill_is_not_de_gammaed_on_its_way_to_the_target() {
    // **The regression that shipped, asserted as a value rather than by eye.**
    // `#2563EB` reached a `--snap` capture as `#0420D5` for a week (D-065),
    // behind passing tests and a reviewed screenshot. No browser is involved
    // here, so this fails on any machine with a GPU, including CI.
    let gpu = offscreen::gpu().expect("a GPU");
    let case = scene::cases()
        .into_iter()
        .find(|c| c.name == "flat-fills")
        .expect("the flat-fills case");

    let image = offscreen::render(
        &gpu,
        &case.scene(),
        case.width,
        case.height,
        scene::srgb_to_rgba(case.background),
    )
    .expect("render");

    // The centre of the first rectangle, well away from any edge.
    let rect = case.rects[0];
    let x = (rect.x + rect.w / 2.0) as u32;
    let y = (rect.y + rect.h / 2.0) as u32;
    let [r, g, b, _] = image.at(x, y);

    // **Exact, since the shader took the piecewise sRGB transform**
    // (`0038-srgb-exact`). It measured #2063EC for a week while the decode
    // was `pow(2.2)`; the dark end was worse — #18181B exported as #111114,
    // a designer's token altered on its way into their own repository. If
    // this is off by even one step the transform regressed; if it is
    // #0420D5 the de-gamma bug is back (D-065).
    const INTENDED: [u8; 3] = [0x25, 0x63, 0xEB];
    let got = [r, g, b];
    assert_eq!(
        got, INTENDED,
        "a #2563EB fill must reach the target unchanged; got #{:02X}{:02X}{:02X}",
        got[0], got[1], got[2],
    );
}

#[test]
fn a_rotated_rect_vacates_its_unrotated_corner() {
    // **The negative control for the rotated golden.** The pixel diff against
    // Chrome passes if both sides rotate, but it would also pass if both sides
    // silently ignored their rotation: a well-formed transform Chrome dropped
    // and an instance word the shader never read would agree on an unrotated
    // square. This asserts our render actually turned: the unrotated top-left
    // corner is outside the 30-degree square, so it must be background.
    let gpu = offscreen::gpu().expect("a GPU");
    let case = scene::cases()
        .into_iter()
        .find(|c| c.name == "rotated")
        .expect("the rotated case");

    let image = offscreen::render(
        &gpu,
        &case.scene(),
        case.width,
        case.height,
        scene::srgb_to_rgba(case.background),
    )
    .expect("render");

    let rect = case.rects[0];
    // One pixel inside the unrotated corner, well off the rotated edge.
    let [r, g, b, _] = image.at(rect.x as u32 + 2, rect.y as u32 + 2);
    assert_eq!(
        [r, g, b],
        [0xFF, 0xFF, 0xFF],
        "the unrotated corner must show the background once the rect turns",
    );
    // And the centre is still the fill: the pivot is the rect's own centre.
    let [r, g, b, _] = image.at(
        (rect.x + rect.w / 2.0) as u32,
        (rect.y + rect.h / 2.0) as u32,
    );
    assert_eq!(
        [r, g, b],
        [0x25, 0x63, 0xEB],
        "the centre does not move: rotation is about it",
    );
}

#[test]
fn the_comparison_notices_a_wrong_colour() {
    // The harness has to be shown capable of failing, or the test above is
    // worth nothing. Two images that differ by one obvious step must register.
    let a = Image::new(2, 1, vec![0x25, 0x63, 0xEB, 0xFF, 0, 0, 0, 0xFF]);
    let b = Image::new(2, 1, vec![0x04, 0x20, 0xD5, 0xFF, 0, 0, 0, 0xFF]);
    let difference = compare(&a, &b, TOLERANCE);
    assert_eq!(difference.differing, 1);
    assert!(
        difference.worst_channel > 0x40,
        "{}",
        difference.worst_channel
    );
}

#[test]
fn the_png_encoder_round_trips_through_chrome() {
    // Our encoder writes the artifacts a human reads on failure. If it were
    // wrong, a real mismatch would be reported with unreadable evidence.
    // Chrome is the independent decoder: it opens our PNG and screenshots it.
    let Some(binary) = chrome::find() else {
        panic!("these tests need real Chrome — install it, or set CHROME to its path");
    };
    let dir = artifact_dir("png-roundtrip");

    let mut pixels = Vec::new();
    for y in 0..8_u32 {
        for x in 0..8_u32 {
            let on = (x + y) % 2 == 0;
            pixels.extend_from_slice(if on {
                &[0x25, 0x63, 0xEB, 0xFF]
            } else {
                &[0xFF, 0x21, 0x21, 0xFF]
            });
        }
    }
    let original = Image::new(8, 8, pixels);
    let path = dir.join("source.png");
    original.write_png(&path).expect("write");

    let html = format!(
        "<!doctype html><html><head><style>html,body{{margin:0;padding:0}}\
         img{{display:block;width:8px;height:8px;image-rendering:pixelated}}</style></head>\
         <body><img src=\"file://{}\"></body></html>",
        path.display()
    );
    let seen = chrome::render(&binary, &html, 8, 8, &dir).expect("chrome");
    let difference = compare(&original, &seen, TOLERANCE);
    assert!(
        difference.differing == 0,
        "our PNG does not decode to what we encoded: {} pixels differ, worst {} at {:?}",
        difference.differing,
        difference.worst_channel,
        difference.worst_at,
    );
}

/// Text renders, and keeps rendering the same way.
///
/// **A stability golden, and the reason is worth stating.** Every other case
/// here is pixel-diffed against real Chrome, which is the rule for the exact
/// path. Glyph coverage cannot be: hinting, gamma and subpixel positioning
/// differ by rasterizer, and a tolerance loose enough to pass text would be
/// loose enough to pass a wrong colour. What a browser *can* settle about text
/// is where it sits and how wide it is, and that is measurement, checked in
/// `crates/client` against the same font.
///
/// The reference was generated once and looked at: `AGENTS.md` is explicit
/// that a capture nobody has looked at is evidence something is there and no
/// evidence it is right.
///
/// **Its tolerance is its own, and wider than the colour tests'.** The
/// reference render comes from whichever GPU regenerated it last (a Mac's,
/// as of the sRGB exactness pass) and CI compares on lavapipe, and the two
/// disagree by a few units in the darkest antialiasing fringe of a glyph —
/// three pixels at ±3 was the first failure, at a commit that touched no
/// rendering at all. ±4 absorbs that fringe and cannot pass a wrong colour:
/// a wrong token is tens of units in every channel, and the flat-fill test
/// above still holds colour byte-exact.
const GLYPH_TOLERANCE: u8 = 4;

#[test]
fn text_renders_and_keeps_rendering_the_same_way() {
    let gpu = offscreen::gpu().expect("a GPU");
    let (scene, atlas, width, height) = scene::text_case();

    let ours = offscreen::render_with(
        &gpu,
        &scene,
        width,
        height,
        scene::srgb_to_rgba(0xFFFFFF),
        Some(&atlas),
    )
    .expect("rendering the text case");

    let dir = artifact_dir("text");
    std::fs::create_dir_all(&dir).expect("an artifact directory");
    let path = std::path::Path::new("tests/reference/text.png");

    // The ink is dark on white, so a pixel well below mid grey is a glyph.
    let inked = ours
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] < 128 && p[3] > 128)
        .count();
    assert!(
        inked > 200,
        "the word is actually drawn: {inked} inked pixels",
    );
    assert!(
        inked < (width * height / 3) as usize,
        "and it is a word, not a filled box: {inked} inked pixels",
    );

    if !path.exists() {
        std::fs::write(path, ours.to_png()).expect("writes");
        panic!(
            "no reference yet; wrote one to {}. Look at it, then run again.",
            path.display(),
        );
    }

    let reference =
        chrome::decode_png(&std::fs::read(path).expect("the reference")).expect("decodes");
    let difference = compare(&ours, &reference, GLYPH_TOLERANCE);
    if difference.differing > 0 {
        let out = dir.join("actual.png");
        std::fs::write(&out, ours.to_png()).expect("writes");
        panic!(
            "the rasterizer changed: {} pixels differ. New render at {}",
            difference.differing,
            out.display(),
        );
    }
}

/// A half-opacity fill blends in linear light: `#2563EB` at `opacity-50` over
/// white reaches the target as **#BDC6F5**.
///
/// **The expected bytes are computed, not eyeballed**, through the same exact
/// piecewise sRGB transform the shader uses, so the de-gamma class of bug
/// (D-065) cannot hide in a blend the way it hid in a flat fill. No browser
/// in this one, and deliberately: the target is `Rgba8UnormSrgb`, so the
/// hardware blends in linear light, while a browser composites on the encoded
/// values and lands at #92B1F5. That divergence is a real, recorded limit of
/// the exact path's translucency today; what this test pins is that our half
/// of it never drifts silently.
#[test]
fn a_half_opacity_fill_blends_in_linear_light_to_bdc6f5() {
    let gpu = offscreen::gpu().expect("a GPU");

    let mut half = scene::Case {
        name: "opacity",
        width: 64,
        height: 64,
        background: 0xFFFFFF,
        rects: vec![scene::Rect::solid(0.0, 0.0, 64.0, 64.0, 0x2563EB)],
    }
    .scene();
    for node in half.nodes_mut() {
        node.fill[3] = 0.5;
    }

    let image =
        offscreen::render(&gpu, &half, 64, 64, scene::srgb_to_rgba(0xFFFFFF)).expect("render");
    let [r, g, b, _] = image.at(32, 32);

    // 0.5 * linear(channel) + 0.5 * linear(white), re-encoded.
    let srgb_to_linear = |c: f64| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let linear_to_srgb = |c: f64| {
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let expect = |byte: u32| {
        let blended = 0.5 * srgb_to_linear(f64::from(byte) / 255.0) + 0.5;
        (linear_to_srgb(blended) * 255.0).round() as i32
    };
    let want = [expect(0x25), expect(0x63), expect(0xEB)];
    assert_eq!(want, [0xBD, 0xC6, 0xF5], "the arithmetic says #BDC6F5");

    // One step of slack for the GPU's own float rounding; a colour-space bug
    // is tens of steps.
    for (got, want) in [r, g, b].into_iter().zip(want) {
        assert!(
            (i32::from(got) - want).abs() <= 1,
            "a #2563EB fill at half opacity over white must blend to #BDC6F5; \
             got #{r:02X}{g:02X}{b:02X}",
        );
    }
}

/// The three blend modes at mid values, where linear and encoded blending
/// legitimately part ways: pinned by value, like the opacity golden above.
///
/// **The expected bytes are computed, not eyeballed**, through the same exact
/// piecewise sRGB transform the shader uses. No browser in this one, and
/// deliberately: the target is `Rgba8UnormSrgb`, so the blend unit multiplies,
/// screens and sums **linear light**, while Chrome composites `mix-blend-mode`
/// on the encoded bytes. For `#2563EB` over `#808080` that is #0D2E75 here
/// against Chrome's #133276 (multiply), #8498F0 against #92B1F5 (screen), and
/// #859EFF against #A5E3FF (plus-lighter). That divergence is a real, recorded
/// limit of the exact path's blending today; the Chrome-diffed `blend-*` cases
/// hold the two together where the spaces agree (channels of exactly 0 and 1),
/// and this pins that our half never drifts silently.
///
/// The backdrop is a *drawn* rect, not the clear colour, so the GPU really
/// does switch pipelines between two runs mid-pass: a run-splitting bug lands
/// here as the wrong bytes, not only in the unit tests.
#[test]
fn blend_modes_blend_in_linear_light_to_their_computed_bytes() {
    let gpu = offscreen::gpu().expect("a GPU");

    let srgb_to_linear = |c: f64| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let linear_to_srgb = |c: f64| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let channel = |byte: u32| srgb_to_linear(f64::from(byte) / 255.0);

    // The CSS definitions, in linear light over an opaque mid-grey backdrop.
    type Formula = fn(f64, f64) -> f64;
    let cases: [(Blend, Formula, [u8; 3]); 3] = [
        (Blend::Multiply, |s, d| s * d, [0x0D, 0x2E, 0x75]),
        (Blend::Screen, |s, d| s + d - s * d, [0x84, 0x98, 0xF0]),
        (Blend::Plus, |s, d| s + d, [0x85, 0x9E, 0xFF]),
    ];
    for (blend, formula, pinned) in cases {
        let case = scene::Case {
            name: "blend-value",
            width: 64,
            height: 64,
            background: 0xFFFFFF,
            rects: vec![
                scene::Rect::solid(0.0, 0.0, 64.0, 64.0, 0x808080),
                scene::Rect::solid(16.0, 16.0, 32.0, 32.0, 0x2563EB).blended(blend),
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
        let [r, g, b, _] = image.at(32, 32);

        let want: Vec<i32> = [0x25_u32, 0x63, 0xEB]
            .into_iter()
            .map(|byte| {
                (linear_to_srgb(formula(channel(byte), channel(0x80))) * 255.0).round() as i32
            })
            .collect();
        assert_eq!(
            want.iter()
                .map(|w| u8::try_from(*w).unwrap())
                .collect::<Vec<_>>(),
            pinned,
            "{blend:?}: the arithmetic itself moved",
        );
        // One step of slack for the GPU's own float rounding; a wrong factor
        // or a colour-space bug is tens of steps.
        for (got, want) in [r, g, b].into_iter().zip(want) {
            assert!(
                (i32::from(got) - want).abs() <= 1,
                "{blend:?}: #2563EB over #808080 must reach \
                 #{:02X}{:02X}{:02X}; got #{r:02X}{g:02X}{b:02X}",
                pinned[0],
                pinned[1],
                pinned[2],
            );
        }
        // And outside the blended rect the backdrop is untouched: a blend
        // state that leaked into the normal run would show here.
        let [r, g, b, _] = image.at(4, 4);
        assert_eq!(
            [r, g, b],
            [0x80, 0x80, 0x80],
            "{blend:?}: the backdrop outside the blend must stay #808080",
        );
    }
}

/// A translucent multiply: the alpha-handling half of the blend states.
///
/// **This case exists because every opaque case passes without it.** With
/// `as = 1`, `OneMinusSrcAlpha` and `Zero` are both zero, so a multiply whose
/// destination factor dropped the backdrop entirely sailed through the opaque
/// tests when it was tried against them deliberately. Only a source with real
/// alpha separates `lerp(Cb, Cs * Cb, as)`, the CSS answer, from `as * Cs *
/// Cb`, the plausible-looking wrong one.
///
/// CSS multiply at `as = 0.5` over opaque `#808080`:
/// `co = 0.5 * Cb + 0.5 * (Cs * Cb)` in linear light, which for `#2563EB`
/// re-encodes to **#5D627B**.
#[test]
fn a_half_opacity_multiply_keeps_the_backdrop_underneath() {
    let gpu = offscreen::gpu().expect("a GPU");

    let case = scene::Case {
        name: "blend-alpha",
        width: 64,
        height: 64,
        background: 0xFFFFFF,
        rects: vec![
            scene::Rect::solid(0.0, 0.0, 64.0, 64.0, 0x808080),
            scene::Rect::solid(16.0, 16.0, 32.0, 32.0, 0x2563EB).blended(Blend::Multiply),
        ],
    };
    let mut scene = case.scene();
    scene.nodes_mut()[1].fill[3] = 0.5;

    let image =
        offscreen::render(&gpu, &scene, 64, 64, scene::srgb_to_rgba(0xFFFFFF)).expect("render");
    let [r, g, b, _] = image.at(32, 32);

    let srgb_to_linear = |c: f64| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let linear_to_srgb = |c: f64| {
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    let expect = |byte: u32| {
        let s = srgb_to_linear(f64::from(byte) / 255.0);
        let d = srgb_to_linear(f64::from(0x80) / 255.0);
        (linear_to_srgb(0.5 * d + 0.5 * (s * d)) * 255.0).round() as i32
    };
    let want = [expect(0x25), expect(0x63), expect(0xEB)];
    assert_eq!(want, [0x5D, 0x62, 0x7B], "the arithmetic says #5D627B");

    for (got, want) in [r, g, b].into_iter().zip(want) {
        assert!(
            (i32::from(got) - want).abs() <= 1,
            "half-alpha multiply over #808080 must reach #5D627B; \
             got #{r:02X}{g:02X}{b:02X}",
        );
    }
}

/// The shader's shadow math, ported to f64 for computing expectations.
///
/// **The same approximation, deliberately**: the erf polynomial, the 0.35
/// sigma floor and the eight midpoint samples all match `canvas.wgsl`, so a
/// probe expectation is exact up to GPU float rounding and a drift in either
/// copy fails a byte-level assertion instead of hiding inside a tolerance.
mod shadow_math {
    pub fn gaussian(x: f64, sigma: f64) -> f64 {
        let pi = core::f64::consts::PI;
        (-(x * x) / (2.0 * sigma * sigma)).exp() / ((2.0 * pi).sqrt() * sigma)
    }

    pub fn erf(x: f64) -> f64 {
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
    pub fn mask(point: [f64; 2], half: [f64; 2], sigma: f64, corner: f64) -> f64 {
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
    pub fn encode(l: f64) -> f64 {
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
