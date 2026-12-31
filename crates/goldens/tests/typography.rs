//! Phase C's typography goldens: wrapped leading, tracking, decoration and
//! the ellipsis, pinned three ways.
//!
//! **Why three.** Glyph coverage cannot be pixel-diffed against Chrome
//! (hinting, gamma and subpixel positioning differ by rasterizer; see
//! `golden.rs`'s text case), so each claim is held by the strongest honest
//! instrument: a *stability* golden against a looked-at reference PNG for
//! the pixels; *value pins* computed in-test for the geometry (baselines,
//! run widths, the 2x doubling); and a *structural* diff against real
//! Chrome, through the same Inter file embedded as a data URI, for the one
//! thing a browser can settle about text: where the lines sit and how wide
//! they run.

use goldens::image::{Image, compare};
use goldens::{chrome, offscreen, typo};
use typeset::line;

/// The glyph tolerance `golden.rs` establishes: the reference render comes
/// from whichever GPU regenerated it last and CI compares on lavapipe,
/// which disagree by a few units in the darkest antialiasing fringe.
const GLYPH_TOLERANCE: u8 = 4;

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

fn render(case: &typo::TextCase, gpu: &offscreen::Gpu) -> Image {
    let (scene, atlas) = case.scene();
    offscreen::render_with(
        gpu,
        &scene,
        case.width,
        case.height,
        goldens::scene::srgb_to_rgba(0xFFFFFF),
        Some(&atlas),
    )
    .unwrap_or_else(|e| panic!("rendering {}: {e}", case.name))
}

/// Whether a pixel carries ink. The threshold is deliberately light
/// (meaningful coverage, not "mostly black"): our target blends coverage in
/// linear light and Chrome in encoded space, so the darkest fringe differs,
/// and a band edge read at a dark threshold would move with the renderer
/// rather than with the glyphs.
fn inked(pixel: [u8; 4]) -> bool {
    pixel[0] < 192 && pixel[3] > 128
}

/// Rows that carry ink, grouped into bands.
fn ink_bands(image: &Image) -> Vec<(u32, u32)> {
    let mut bands: Vec<(u32, u32)> = Vec::new();
    for y in 0..image.height {
        let has_ink = (0..image.width).any(|x| inked(image.at(x, y)));
        // A fringe row lighter than the threshold can split one line's ink
        // in two; a gap of up to two rows is antialiasing, not a new line.
        match (has_ink, bands.last_mut()) {
            (true, Some((_, end))) if y - *end <= 3 => *end = y,
            (true, _) => bands.push((y, y)),
            (false, _) => {}
        }
    }
    bands
}

/// The leftmost and rightmost inked columns within a row band.
fn ink_span(image: &Image, band: (u32, u32)) -> (u32, u32) {
    let mut left = u32::MAX;
    let mut right = 0;
    for y in band.0..=band.1 {
        for x in 0..image.width {
            if inked(image.at(x, y)) {
                left = left.min(x);
                right = right.max(x);
            }
        }
    }
    (left, right)
}

/// Every case renders, and keeps rendering the way the looked-at reference
/// shows. A missing reference is written and the test asks to be looked at,
/// exactly as `golden.rs`'s text case does.
#[test]
fn the_typography_cases_render_and_keep_rendering_the_same_way() {
    let gpu = offscreen::gpu().expect("a GPU");
    let mut failures = Vec::new();
    for case in typo::cases() {
        let ours = render(&case, &gpu);
        let ink_count = (0..ours.height)
            .flat_map(|y| (0..ours.width).map(move |x| (x, y)))
            .filter(|&(x, y)| inked(ours.at(x, y)))
            .count();
        assert!(
            ink_count > 80,
            "{}: the text is actually drawn ({ink_count} px)",
            case.name,
        );

        let path = std::path::Path::new("tests/reference").join(format!("{}.png", case.name));
        if !path.exists() {
            std::fs::write(&path, ours.to_png()).expect("writes");
            failures.push(format!(
                "{}: no reference yet; wrote one to {}. Look at it, then run again.",
                case.name,
                path.display(),
            ));
            continue;
        }
        let reference =
            chrome::decode_png(&std::fs::read(&path).expect("the reference")).expect("decodes");
        let difference = compare(&ours, &reference, GLYPH_TOLERANCE);
        // A dozen pixels is cross-rasteriser antialiasing: the references
        // were rendered on Metal and CI rasterises on llvmpipe, which
        // rounds a handful of glyph-edge pixels past the channel
        // tolerance (4 on the worst case observed). A real break is three
        // orders of magnitude louder: the deliberate 2px leading skew
        // moved 2565 pixels at 1x.
        if difference.differing > 12 {
            let out = artifact_dir(case.name).join("actual.png");
            std::fs::write(&out, ours.to_png()).expect("writes");
            failures.push(format!(
                "{}: {} pixels differ from the reference. New render at {}",
                case.name,
                difference.differing,
                out.display(),
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The geometry, pinned by value: two lines, each baseline half the extra
/// leading down its slot, widths from the same advances the measure uses,
/// and the 2x case exactly double in every number.
#[test]
fn the_wrapped_block_pins_its_baselines_and_widths() {
    let cases = typo::cases();
    let one = &cases[0];
    let two = &cases[1];

    let laid = line::lines(one.text, &one.options, one.wrap);
    assert_eq!(laid.len(), 2, "the paragraph wraps to two lines: {laid:?}");

    let flow_1x = one.flow();
    let flow_2x = two.flow();
    let natural = typeset::measure("", typeset::Face::Regular, 16.0)
        .expect("parses")
        .height;
    let ascent = typeset::ascent(typeset::Face::Regular, 16.0);
    for (index, expected_line) in laid.iter().enumerate() {
        let expected_baseline = (28.0 - natural) / 2.0 + ascent + index as f32 * 28.0;
        let on_line: Vec<&line::PlacedGlyph> = flow_1x
            .glyphs
            .iter()
            .filter(|g| (g.baseline - expected_baseline).abs() < 0.01)
            .collect();
        assert!(
            !on_line.is_empty(),
            "line {index} sits at baseline {expected_baseline}",
        );
        // The run's width is the measured width of its slice.
        let slice = &one.text[expected_line.start..expected_line.end];
        let measured = typeset::measure(slice, typeset::Face::Regular, 16.0)
            .expect("parses")
            .width;
        assert!(
            (expected_line.width - measured).abs() < 0.01,
            "line {index}: {} vs {measured}",
            expected_line.width,
        );
    }

    // 2x is exactly double: same glyph count, every position twice as far.
    assert_eq!(flow_1x.glyphs.len(), flow_2x.glyphs.len());
    for (a, b) in flow_1x.glyphs.iter().zip(&flow_2x.glyphs) {
        assert_eq!(a.gid, b.gid, "the same glyphs in the same order");
        assert!((b.x - 2.0 * a.x).abs() < 0.01, "{} vs 2 x {}", b.x, a.x);
        assert!(
            (b.baseline - 2.0 * a.baseline).abs() < 0.01,
            "{} vs 2 x {}",
            b.baseline,
            a.baseline,
        );
    }
    assert!((flow_2x.height - 2.0 * flow_1x.height).abs() < 0.01);
}

/// Tracking widens the drawn run by exactly one step per glyph, and the
/// decoration rules sit where the face's tables put them: the underline
/// below the baseline, the strike above it, both as wide as the run.
#[test]
fn tracking_and_decoration_pin_their_geometry() {
    let cases = typo::cases();
    let tracked = &cases[2];
    let flow = tracked.flow();
    let plain = typeset::measure(tracked.text, typeset::Face::Regular, 20.0)
        .expect("parses")
        .width;
    let last = flow.glyphs.last().expect("glyphs");
    let glyphs = tracked.text.chars().count() as f32;
    // The last pen position is the plain width plus a step for every glyph
    // before the last one.
    let expected_last_x = plain
        - typeset::measure("e", typeset::Face::Regular, 20.0)
            .expect("parses")
            .width
        + (glyphs - 1.0) * 2.0;
    assert!(
        (last.x - expected_last_x).abs() < 0.05,
        "{} vs {expected_last_x}",
        last.x,
    );

    let deco = &cases[3];
    let flow = deco.flow();
    assert_eq!(flow.rules.len(), 2, "underline and strike");
    let baseline = flow.glyphs[0].baseline;
    let (under, strike) = (flow.rules[0], flow.rules[1]);
    assert!(under.y > baseline && strike.y < baseline);
    let width = typeset::measure(deco.text, typeset::Face::Regular, 20.0)
        .expect("parses")
        .width;
    assert!((under.w - width).abs() < 0.6, "{} vs {width}", under.w);

    let truncate = &cases[4];
    let flow = truncate.flow();
    let ellipsis = typeset::face_of(typeset::Face::Regular)
        .and_then(|f| f.cmap().ok().and_then(|c| c.map_codepoint('…' as u32)))
        .expect("Inter has an ellipsis")
        .0;
    let last = flow.glyphs.last().expect("glyphs");
    assert_eq!(last.gid, ellipsis, "the cut line ends in the ellipsis");
    assert!(last.x < truncate.box_size[0]);
}

/// Real Chrome, same Inter bytes, same box: the lines sit in the same row
/// bands and run to the same edges. This is the diff a browser can honestly
/// hold for text (`golden.rs`): where it sits and how wide it is.
#[test]
fn chrome_agrees_where_the_wrapped_lines_sit() {
    let binary = chrome::find().expect(
        "these tests need real Chrome: install it, or set CHROME to its path. \
         A golden suite that skips is a golden suite that passes while wrong.",
    );
    let gpu = offscreen::gpu().expect("a GPU");
    let case = &typo::cases()[0];
    let ours = render(case, &gpu);

    let font = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../typeset/assets/Inter-Regular.ttf"),
    )
    .expect("the embedded face's bytes");
    let html = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>\
         @font-face{{font-family:'GoldenInter';src:url(data:font/ttf;base64,{font}) format('truetype');}}\
         html,body{{margin:0;padding:0;background:#FFFFFF;}}\
         #t{{position:absolute;left:{x}px;top:{y}px;width:{w}px;\
         font-family:'GoldenInter';font-size:16px;line-height:28px;color:#11181C;}}\
         </style></head><body><div id=\"t\">{text}</div></body></html>",
        font = base64(&font),
        x = case.at[0],
        y = case.at[1],
        w = case.box_size[0],
        text = case.text,
    );
    let dir = artifact_dir("typo-chrome");
    let theirs = chrome::render(&binary, &html, case.width, case.height, &dir).expect("chrome");

    let our_bands = ink_bands(&ours);
    let chrome_bands = ink_bands(&theirs);
    assert_eq!(
        chrome_bands.len(),
        2,
        "Chrome wraps the paragraph to the same two lines: {chrome_bands:?}",
    );
    assert_eq!(our_bands.len(), 2, "and so do we: {our_bands:?}");
    for (index, (ours_band, chrome_band)) in our_bands.iter().zip(&chrome_bands).enumerate() {
        assert!(
            ours_band.0.abs_diff(chrome_band.0) <= 2 && ours_band.1.abs_diff(chrome_band.1) <= 2,
            "line {index}: our rows {ours_band:?} vs Chrome's {chrome_band:?}",
        );
        let our_span = ink_span(&ours, *ours_band);
        let chrome_span = ink_span(&theirs, *chrome_band);
        assert!(
            our_span.0.abs_diff(chrome_span.0) <= 3 && our_span.1.abs_diff(chrome_span.1) <= 3,
            "line {index}: our columns {our_span:?} vs Chrome's {chrome_span:?}",
        );
    }
}

/// Plain base64, for the data URI. Twenty lines beats a dependency.
fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}
