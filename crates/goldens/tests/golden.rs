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
use goldens::{chrome, offscreen, scene, test_image};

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

    // The one test image every image case shares, uploaded only where a
    // case asks: the un-uploaded state is itself a case below
    // (`an_image_before_its_bytes_draws_the_plain_fill`).
    let ramp = test_image::test_image();
    let uploads = [canvas::ImageUpload {
        key: test_image::NAME,
        width: ramp.width,
        height: ramp.height,
        pixels: &ramp.pixels,
    }];

    let mut failures = Vec::new();
    for case in scene::cases() {
        let dir = artifact_dir(case.name);

        let ours = offscreen::render_full(
            &gpu,
            &case.scene(),
            case.width,
            case.height,
            scene::srgb_to_rgba(case.background),
            None,
            if case.has_images() { &uploads[..] } else { &[] },
        )
        .unwrap_or_else(|e| panic!("rendering {}: {e}", case.name));

        let theirs = chrome::render(&binary, &case.html(), case.width, case.height, &dir)
            .unwrap_or_else(|e| panic!("chrome rendering {}: {e}", case.name));

        let difference = compare(&ours, &theirs, case.channel_tolerance());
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

/// **The negative control for the flip goldens.** The pixel diff passes if
/// both sides flip, and it would also pass if both sides ignored the flip:
/// the twin's transform dropped and an instance word never read would agree
/// on an unmirrored image. This asserts our render actually mirrored, by
/// the corner markers: each flipped rect's top-left block must be the
/// marker that started in the mirrored corner.
#[test]
fn the_flips_actually_mirrored() {
    let gpu = offscreen::gpu().expect("a GPU");
    let case = scene::cases()
        .into_iter()
        .find(|c| c.name == "image-flip")
        .expect("the image-flip case");
    let ramp = test_image::test_image();
    let uploads = [canvas::ImageUpload {
        key: test_image::NAME,
        width: ramp.width,
        height: ramp.height,
        pixels: &ramp.pixels,
    }];
    let image = offscreen::render_full(
        &gpu,
        &case.scene(),
        case.width,
        case.height,
        scene::srgb_to_rgba(case.background),
        None,
        &uploads,
    )
    .expect("render");

    // Six texels into each rect: inside the 13x14 pixel block that the
    // fill fit scales the 12x12 corner marker to.
    let probe = |rect: &scene::Rect| image.at(rect.x as u32 + 6, rect.y as u32 + 6);

    // Flip x: the white top-right marker arrives at the top left.
    let [r, g, b, _] = probe(&case.rects[0]);
    assert!(
        r > 0xC0 && g > 0xC0 && b > 0xC0,
        "flip-x puts white at the top left; got #{r:02X}{g:02X}{b:02X}",
    );
    // Flip y: the black bottom-left marker arrives at the top left.
    let [r, g, b, _] = probe(&case.rects[1]);
    assert!(
        r < 0x30 && g < 0x30 && b < 0x30,
        "flip-y puts black at the top left; got #{r:02X}{g:02X}{b:02X}",
    );
    // Both: the yellow bottom-right marker arrives at the top left.
    let [r, g, b, _] = probe(&case.rects[2]);
    assert!(
        r > 0xC0 && g > 0xC0 && b < 0x40,
        "flip-xy puts yellow at the top left; got #{r:02X}{g:02X}{b:02X}",
    );
}

/// **The loading state, pinned.** An image fill whose bytes have not been
/// uploaded draws the node's plain fill: documented on `canvas::ImageFill`,
/// asserted here so a regression cannot quietly turn it into a hole or a
/// stale sample. The same scene with the bytes draws the ramp, which is the
/// control that the first half measured what it meant to.
#[test]
fn an_image_before_its_bytes_draws_the_plain_fill() {
    let gpu = offscreen::gpu().expect("a GPU");
    let case = scene::cases()
        .into_iter()
        .find(|c| c.name == "image-none")
        .expect("the image-none case");
    let rect = case.rects[0];
    let (cx, cy) = (
        (rect.x + rect.w / 2.0) as u32,
        (rect.y + rect.h / 2.0) as u32,
    );

    let without = offscreen::render(
        &gpu,
        &case.scene(),
        case.width,
        case.height,
        scene::srgb_to_rgba(case.background),
    )
    .expect("render");
    let [r, g, b, _] = without.at(cx, cy);
    assert_eq!(
        [r, g, b],
        [0x17, 0xC9, 0x64],
        "before the bytes arrive, the fill shows, exactly",
    );

    let ramp = test_image::test_image();
    let uploads = [canvas::ImageUpload {
        key: test_image::NAME,
        width: ramp.width,
        height: ramp.height,
        pixels: &ramp.pixels,
    }];
    let with = offscreen::render_full(
        &gpu,
        &case.scene(),
        case.width,
        case.height,
        scene::srgb_to_rgba(case.background),
        None,
        &uploads,
    )
    .expect("render");
    let [r, g, b, _] = with.at(cx, cy);
    assert_ne!(
        [r, g, b],
        [0x17, 0xC9, 0x64],
        "with the bytes, the centre is the ramp, not the fill",
    );
}
