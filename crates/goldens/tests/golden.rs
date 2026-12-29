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

use goldens::image::{Image, compare};
use goldens::{chrome, offscreen, scene};

/// Per-channel allowance, and **a measurement rather than a guess**.
///
/// `canvas.wgsl` converts sRGB to linear with `pow(c, 2.2)`, which is an
/// approximation of the piecewise sRGB transform rather than the transform.
/// Swept over all 256 input values against the exact curve, the approximation
/// is wrong by at most **9/255**, worst in the dark end (`0x0F` arrives as
/// `0x06`). The goldens measured exactly that: `#2563EB` arrives as `#2063EC`
/// and `#FF2121` as `#FF1B1B`, both predicted to the byte.
///
/// So this is the cost of a known, filed defect — see `0038-srgb-exact` — not
/// a fudge factor for an unknown one. It still catches the class that actually
/// shipped: the de-gamma bug moved a channel by more than `0x40`.
///
/// **Tighten this to 2 when the shader uses the exact transform.** A tolerance
/// that outlives its reason becomes a place for the next bug to hide.
const TOLERANCE: u8 = 9;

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

    // What the shader produces today: `pow(c, 2.2)` instead of the exact sRGB
    // transform, which costs at most 9/255 and lands `#2563EB` on `#2063EC`.
    // Pinned rather than rounded away, so the day somebody fixes the shader
    // (`0038-srgb-exact`) this test tells them to tighten it rather than
    // silently accepting either answer.
    const MEASURED: [u8; 3] = [0x20, 0x63, 0xEC];
    const INTENDED: [u8; 3] = [0x25, 0x63, 0xEB];

    let got = [r, g, b];
    for c in 0..3 {
        assert!(
            got[c].abs_diff(MEASURED[c]) <= 1,
            "a #2563EB fill reached the target as #{:02X}{:02X}{:02X}, \
             where this renderer has measured #2063EC. \
             If it is now #{:02X}{:02X}{:02X} the shader was fixed — tighten \
             this test and TOLERANCE. If it is #0420D5 the de-gamma bug is \
             back (D-065).",
            got[0],
            got[1],
            got[2],
            INTENDED[0],
            INTENDED[1],
            INTENDED[2],
        );
    }

    // And the bound that matters regardless of which transform is in use: a
    // de-gamma takes the red channel from 0x25 to 0x04 and the blue from 0xEB
    // to 0xD5. Nothing within 9/255 of the intended colour can do that.
    for c in 0..3 {
        assert!(
            got[c].abs_diff(INTENDED[c]) <= TOLERANCE,
            "#{:02X}{:02X}{:02X} is more than {TOLERANCE}/255 from #2563EB — \
             that is a colour-space bug, not rounding.",
            got[0],
            got[1],
            got[2],
        );
    }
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
    let difference = compare(&ours, &reference, TOLERANCE);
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
