//! The dash pins Chrome cannot judge, asserted on our own render.
//!
//! The Chrome diff proves the picture matches; what it cannot pin is the
//! *period*: a pattern off by a fraction stretches into the tolerance band
//! and hides. These tests scan rendered rows for on/off runs and hold them
//! against `canvas::dash::pattern`, the Rust mirror of the shader's fit, so
//! the two copies cannot drift apart without a counted-pixel failure. No
//! browser is involved, so they fail on any machine with a GPU, incl. CI.

use canvas::dash::{self, StrokeStyle};
use goldens::{offscreen, scene};

/// On/off runs along a scan, like the probe the Chrome pattern was
/// measured with.
fn runs(bits: impl Iterator<Item = bool>) -> Vec<(bool, u32)> {
    let mut out: Vec<(bool, u32)> = Vec::new();
    for on in bits {
        match out.last_mut() {
            Some((v, n)) if *v == on => *n += 1,
            _ => out.push((on, 1)),
        }
    }
    out
}

fn render(case: &scene::Case) -> goldens::image::Image {
    let gpu = offscreen::gpu().expect("a GPU");
    offscreen::render(
        &gpu,
        &case.scene(),
        case.width,
        case.height,
        scene::srgb_to_rgba(case.background),
    )
    .expect("render")
}

/// A 4px dashed border on a 200px side: the fitted pattern is exactly
/// 17 dashes of 8 with gaps of 4 (`dash::pattern` pins the arithmetic
/// against the measured Chrome runs; this pins the shader against it).
/// The geometry puts every run boundary on the pixel grid, so the scan
/// must come out crisp: any 7 or 9 is a half-texel drift.
#[test]
fn the_rendered_dash_runs_match_the_fitted_pattern() {
    let case = scene::Case {
        name: "dash-pin",
        width: 256,
        height: 128,
        background: 0xFFFFFF,
        rects: vec![
            scene::Rect::solid(16.0, 16.0, 200.0, 96.0, 0xFFFFFF)
                .bordered(4.0, 0x11181C)
                .dashed(),
        ],
    };
    let image = render(&case);
    let fitted = dash::pattern(4.0, StrokeStyle::Dashed, 200.0).expect("fits");
    assert_eq!((fitted.dash, fitted.gap, fitted.count), (8.0, 4.0, 17));

    // The top border's middle row, across the full side.
    let scanned = runs((16..216).map(|x| image.at(x, 18)[0] < 128));
    assert_eq!(scanned.len(), 33, "17 dashes and 16 gaps");
    for (i, (on, len)) in scanned.iter().enumerate() {
        assert_eq!(*on, i % 2 == 0, "run {i} alternates");
        assert_eq!(*len, if *on { 8 } else { 4 }, "run {i} is the pattern's");
    }
    // The left border too: the vertical fit is its own length's.
    let fitted = dash::pattern(4.0, StrokeStyle::Dashed, 96.0).expect("fits");
    assert_eq!(fitted.count, 8);
    let scanned = runs((16..112).map(|y| image.at(18, y)[0] < 128));
    assert_eq!(
        scanned.iter().filter(|(on, _)| *on).count(),
        8,
        "eight dashes down the left side",
    );
}

/// Dotted is round: disks of diameter w on the border's centreline. The
/// centre row counts the fitted dots at full width; a row 1.5px off the
/// centreline must see them narrower, which a square pattern would fail.
#[test]
fn the_rendered_dots_are_round_and_counted() {
    let case = scene::Case {
        name: "dot-pin",
        width: 256,
        height: 128,
        background: 0xFFFFFF,
        rects: vec![
            scene::Rect::solid(16.0, 16.0, 200.0, 96.0, 0xFFFFFF)
                .bordered(4.0, 0x11181C)
                .dotted(),
        ],
    };
    let image = render(&case);
    let fitted = dash::pattern(4.0, StrokeStyle::Dotted, 200.0).expect("fits");
    assert_eq!((fitted.dash, fitted.count), (4.0, 26));

    // The centreline row (dn = 0 at y = 18 for a 4px top border).
    let centre = runs((16..216).map(|x| image.at(x, 18)[0] < 128));
    let dots: Vec<u32> = centre
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, n)| *n)
        .collect();
    assert_eq!(dots.len(), 26, "the fitted count reaches the pixels");
    assert!(
        dots.iter().all(|n| (3..=5).contains(n)),
        "full width at the centreline: {dots:?}",
    );

    // A row near the border's outer edge cuts the disks off-centre: every
    // run must be narrower than the diameter, or the dots are squares.
    let edge = runs((16..216).map(|x| image.at(x, 16)[0] < 128));
    let caps: Vec<u32> = edge.iter().filter(|(on, _)| *on).map(|(_, n)| *n).collect();
    assert_eq!(caps.len(), 26, "every dot still shows at its cap");
    assert!(
        caps.iter().all(|n| *n <= 3),
        "a disk narrows toward its rim; squares would stay 4 wide: {caps:?}",
    );
}

/// The degenerate side draws solid: a box too short for two dashes keeps
/// its border, Chrome's own behaviour, rather than inventing a fraction.
#[test]
fn a_side_too_short_for_two_dashes_draws_solid() {
    let case = scene::Case {
        name: "dash-degenerate",
        width: 64,
        height: 64,
        background: 0xFFFFFF,
        rects: vec![
            scene::Rect::solid(24.0, 24.0, 14.0, 14.0, 0xFFFFFF)
                .bordered(4.0, 0x11181C)
                .dashed(),
        ],
    };
    assert!(dash::pattern(4.0, StrokeStyle::Dashed, 14.0).is_none());
    let image = render(&case);
    let scanned = runs((24..38).map(|x| image.at(x, 26)[0] < 128));
    assert_eq!(scanned.len(), 1, "one unbroken run");
    assert!(scanned[0].0, "and it is ink");
}
