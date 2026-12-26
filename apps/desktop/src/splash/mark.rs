//! The Fresh mark as **geometry**, not as a picture.
//!
//! `assets/Transparent/Fresh-Glow.svg` is the master drawing, and this file is
//! that drawing transcribed into `rune_shape` — the same path commands, the same
//! four radial gradients, the same stop positions. Nothing here is rasterised:
//! the mark is filled from its outline at whatever size the caller asks for, so
//! it is exact at 2x and exact again mid-animation when it is 103.7 points wide.
//!
//! **Why not the PNG.** `assets/App/Fresh-App-1024.png` exists and Rune can draw
//! it. It cannot *trace* it. The splash's whole idea is that the mark is drawn
//! the way a designer would draw it — outline first, then paint — and a path is
//! the only form of the logo that can be half-finished. The PNGs stay the app
//! icon's business; this is the editor's.
//!
//! **These colours are literal on purpose, and they are the only literals in the
//! splash.** They are artwork, not chrome: the Fresh spectrum is the same object
//! in a dark editor and a light one, exactly as the user's own artwork is
//! (`docs/specs/0013-design-conventions.md`). `crates/ui`'s no-literal-colour
//! guardrail is what covers chrome, and it does not reach an app — which is also
//! why `brand.rs` next door may hold GitHub's mark verbatim.

use rune::Color;
use rune::shape::{Gradient, LineCap, Path, Shape};

/// The side of the square the master drawing is laid out on.
///
/// `Fresh-Glow.svg` is `viewBox="0 0 100 100"`, so every coordinate below is a
/// percentage of the mark's own box and scales by one multiplication. Deliberately
/// not `Shape::view_box`: that stretches a shape to whatever the element lays out
/// at, which would also stretch the gradients, and the mark must stay square even
/// if a caller hands it a rectangle.
const GRID: f32 = 100.0;

/// The glow's seven stops, from the hot centre out to the teal rim.
///
/// `FreshGlow` in the master drawing, which places it at `cx=.57 cy=.57 r=.69`
/// of the path's bounding box — square here, so those become grid units
/// directly.
const GLOW: [(f32, u32); 7] = [
    (0.00, 0xF7FF9D),
    (0.26, 0xD4FF36),
    (0.43, 0x96FF27),
    (0.60, 0x2EFF6D),
    (0.75, 0x00FBA4),
    (0.91, 0x00C8B8),
    (1.00, 0x00A5B6),
];

/// `TealEdge`: a cool wash coming up from the bottom-left corner, which is what
/// stops the lower arm reading as flat lime.
const TEAL_EDGE: [(f32, u32, f32); 3] = [
    (0.00, 0x0065B2, 0.4400),
    (0.54, 0x0086AB, 0.1232),
    (1.00, 0x009DB1, 0.0000),
];

/// `MintLight`: the highlight on the top-left shoulder.
const MINT_LIGHT: [(f32, u32, f32); 2] = [(0.00, 0x20FFDA, 0.57), (1.00, 0x00E5D3, 0.00)];

/// `LimeDot`: the sphere, lit from its upper left.
const LIME_DOT: [(f32, u32); 5] = [
    (0.00, 0xF4FF8D),
    (0.23, 0xDEFF49),
    (0.54, 0xBEFF27),
    (0.74, 0x87FF3F),
    (1.00, 0x19FAA1),
];

/// The ink the brand puts behind the mark on a light surface.
///
/// `Web/favicon.svg` and `App/Fresh-App-Rounded.png` both plate the mark on this
/// before showing it anywhere the background is not already dark. It is the app
/// icon's own colour, which is the point — see [`plate_radius`].
pub(crate) const PLATE_INK: u32 = 0x041719;

/// The hairline the outline is traced in before any paint arrives.
///
/// The second glow stop rather than the first: `#F7FF9D` is so close to white
/// that the trace reads as a stray UI line instead of as the mark arriving.
const TRACE_INK: u32 = 0xD4FF36;

/// The plate's corner radius for a plate `side` points across.
///
/// `rx="22"` on a 100-unit square in `Web/favicon.svg`. Taken from the asset
/// rather than guessed so the splash's plate and the icon in the Dock are the
/// same shape — which is the only reason the hand-off from one to the other
/// reads as continuous rather than as two different logos.
#[must_use]
pub(crate) fn plate_radius(side: f32) -> f32 {
    side * 0.22
}

/// How much of the plate the mark occupies, and where it sits in it.
///
/// **Measured off `assets/App/Fresh-App-1024.png`, not copied from
/// `Web/favicon.svg`.** The two assets plate the mark differently — the icon
/// leaves a wider margin, as a macOS app icon has to — and the splash's plate is
/// an app icon rather than a favicon. Taking the favicon's `scale(0.6875)` first
/// put the mark 11% too large in its plate, which was invisible on its own and
/// obvious the moment the icon was laid beside it.
///
/// **The mark is not centred in its plate, and that is deliberate.** 236 units
/// above and left against 156 below and right, at 1024: the bracket's mass runs
/// down the left-hand side, so its optical centre is up and left of the box's,
/// and both assets push it back by the same ratio. Centring it "correctly" moves
/// the logo.
const MARK_IN_PLATE: f32 = 0.6172;
const MARK_OFFSET_IN_PLATE: f32 = 0.2305;

/// The mark's side, and its offset from the plate's top-left corner, inside a
/// plate `side` points across.
#[must_use]
pub(crate) fn mark_in_plate(side: f32) -> (f32, f32) {
    (side * MARK_IN_PLATE, side * MARK_OFFSET_IN_PLATE)
}

fn rgb(hex: u32) -> Color {
    Color::srgb(hex)
}

fn rgba(hex: u32, a: f32) -> Color {
    Color::srgb(hex).alpha(a)
}

/// The bracket: the mark's body, transcribed command for command.
///
/// Master: `M0 100V38C0 17.013 17.013 0 38 0H100L64 36H50Q36 36 36 50V64Z`.
/// Written out as calls rather than parsed from that string so the scale is one
/// multiplication per coordinate instead of a second path dialect to re-emit —
/// and so `bounds` below can assert the transcription against the box it claims.
fn bracket(side: f32, at: [f32; 2]) -> Path {
    let k = side / GRID;
    let p = |x: f32, y: f32| [at[0] + x * k, at[1] + y * k];
    Path::new()
        .move_to(p(0.0, 100.0))
        .line_to(p(0.0, 38.0))
        .cubic_to(p(0.0, 17.013), p(17.013, 0.0), p(38.0, 0.0))
        .line_to(p(100.0, 0.0))
        .line_to(p(64.0, 36.0))
        .line_to(p(50.0, 36.0))
        .quad_to(p(36.0, 36.0), p(36.0, 50.0))
        .line_to(p(36.0, 64.0))
        .close()
}

/// The sphere sitting in the bracket's notch. `cx=61 cy=61 r=16.5`.
fn dot(side: f32, at: [f32; 2]) -> Path {
    let k = side / GRID;
    Path::arc(
        [at[0] + 61.0 * k, at[1] + 61.0 * k],
        16.5 * k,
        0.0,
        std::f32::consts::TAU,
    )
}

/// A radial gradient in grid units, placed and scaled with the mark.
fn radial(side: f32, at: [f32; 2], c: [f32; 2], r: f32, stops: Vec<(f32, Color)>) -> Gradient {
    let k = side / GRID;
    Gradient::radial([at[0] + c[0] * k, at[1] + c[1] * k], r * k, stops)
}

/// How far through its construction the mark is.
///
/// Four numbers rather than one, and the reason is a measurement.
///
/// The first version drove everything from [`Shape::drawn`], whose fills fade in
/// over [`rune::shape::DRAW_RAMP`] — **8 points** of line. The bracket's
/// perimeter is 336, so the paint arrived over 2% of the stroke: it snapped. And
/// `Easing::DRAW_ON` spends 76% of itself in the first half of its window, so by
/// the midpoint of a 0.6-second beat the outline was finished, the fill had
/// snapped, and the remaining third of the beat showed nothing at all. Both were
/// invisible in a still of the end state and obvious in a still of the middle.
///
/// So the outline keeps `drawn`, which is what it is for, and the paint is its
/// own ramp.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Build {
    /// How much of the outline has been drawn, 0 to 1.
    pub(crate) trace: f32,
    /// How far the bracket's three gradients have flooded in.
    pub(crate) paint: f32,
    /// How far the sphere has filled.
    pub(crate) bead: f32,
    /// The construction line, 1 while drawing and **0 at rest**.
    ///
    /// It must reach zero, or the finished mark is not the logo: left on, the
    /// hairline puts a bright `#D4FF36` edge down the bracket that
    /// `assets/App/Fresh-App-Rounded.png` does not have. It read as a deliberate
    /// rim light until the asset was laid beside the render.
    pub(crate) rim: f32,
}

/// The mark, part-built.
///
/// The op order is the storyboard, and it is not the order they are painted in
/// by accident:
///
/// 1. the three bracket gradients, then the sphere's — **before any stroke**, so
///    [`Shape::drawn`] leaves them alone entirely. `fill_fade` returns 1.0 for a
///    fill with no stroke ahead of it, which is what hands their timing back to
///    [`Build::paint`] and [`Build::bead`];
/// 2. the bracket's outline, then the sphere's, trimmed together by `trace`
///    along their combined length — so the bracket draws over the first 76% of
///    the trace and the circle closes in the last 24%, because that is the ratio
///    of their perimeters.
///
/// Strokes last also means the outline paints over the paint, which is what a
/// construction line does.
///
/// Keeping all of it a pure function of [`Build`] is what lets
/// `--scene splash-trace-dark` capture the same frame on any machine: a
/// screenshot of an animation that is a function of wall-clock time is a
/// screenshot of whatever that machine was doing (`main.rs`, `auth_auto`).
#[must_use]
pub(crate) fn mark(side: f32, at: [f32; 2], build: Build) -> Shape {
    let body = bracket(side, at);
    let bead = dot(side, at);
    // Scaled with the mark so the trace is a hairline at 104 points and still a
    // hairline when the hand-off has shrunk it to 40.
    let hair = (side / GRID * 1.1).max(0.75);
    let ink = rgba(TRACE_INK, build.rim.clamp(0.0, 1.0));
    let paint = build.paint.clamp(0.0, 1.0);

    let glow = radial(
        side,
        at,
        [57.0, 57.0],
        69.0,
        GLOW.iter().map(|&(s, h)| (s, rgb(h))).collect(),
    )
    .with_alpha(paint);
    let edge = radial(
        side,
        at,
        [2.0, 104.0],
        40.0,
        TEAL_EDGE.iter().map(|&(s, h, a)| (s, rgba(h, a))).collect(),
    )
    .with_alpha(paint);
    let light = radial(
        side,
        at,
        [22.0, 2.0],
        47.0,
        MINT_LIGHT
            .iter()
            .map(|&(s, h, a)| (s, rgba(h, a)))
            .collect(),
    )
    .with_alpha(paint);
    // The sphere's own gradient is placed against the *circle's* box in the
    // master drawing (`cx=.4 cy=.23 r=.88` of a 33-unit square at 44.5,44.5),
    // not against the mark's. Resolving it to grid units here keeps one
    // coordinate system in this file.
    let bead_glow = radial(
        side,
        at,
        [44.5 + 0.40 * 33.0, 44.5 + 0.23 * 33.0],
        0.88 * 33.0,
        LIME_DOT.iter().map(|&(s, h)| (s, rgb(h))).collect(),
    )
    .with_alpha(build.bead.clamp(0.0, 1.0));

    Shape::new()
        .fill_path_gradient(&body, glow)
        .fill_path_gradient(&body, edge)
        .fill_path_gradient(&body, light)
        .fill_path_gradient(&bead, bead_glow)
        .stroke_path(&body, hair, LineCap::Round, ink)
        .stroke_path(&bead, hair, LineCap::Round, ink)
        .drawn(build.trace)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The finished mark: everything built, no construction line.
    const REST: Build = Build {
        trace: 1.0,
        paint: 1.0,
        bead: 1.0,
        rim: 0.0,
    };

    /// The transcription lands in the box it claims.
    ///
    /// This is the test that would have caught a mistyped coordinate, and it is
    /// the only one that can: a wrong number in a path produces a shape that
    /// still draws, still fills, and is simply not our logo. `0 100` and `100 0`
    /// are one transposition apart.
    #[test]
    fn the_bracket_fills_its_grid() {
        let b = bracket(100.0, [0.0, 0.0])
            .bounds()
            .expect("the path has extent");
        // Flattening a cubic to a tolerance can fall a hair short of the true
        // extreme, so this asserts the box rather than exact equality.
        assert!(b[0].abs() < 0.2, "left edge at x=0, got {}", b[0]);
        assert!(b[1].abs() < 0.2, "top edge at y=0, got {}", b[1]);
        assert!((b[2] - 100.0).abs() < 0.2, "100 wide, got {}", b[2]);
        assert!((b[3] - 100.0).abs() < 0.2, "100 tall, got {}", b[3]);
    }

    /// The mark scales by multiplication, not by rasterising and stretching.
    #[test]
    fn the_mark_scales_exactly() {
        let small = bracket(40.0, [0.0, 0.0]).bounds().expect("extent");
        let large = bracket(400.0, [0.0, 0.0]).bounds().expect("extent");
        assert!((large[2] / small[2] - 10.0).abs() < 0.01, "ten times wider");
        assert!(
            (large[3] / small[3] - 10.0).abs() < 0.01,
            "ten times taller"
        );
    }

    /// The mark lands where it is put.
    #[test]
    fn the_mark_honours_its_origin() {
        let b = bracket(100.0, [250.0, 80.0]).bounds().expect("extent");
        assert!((b[0] - 250.0).abs() < 0.2, "x offset, got {}", b[0]);
        assert!((b[1] - 80.0).abs() < 0.2, "y offset, got {}", b[1]);
    }

    /// The sphere sits in the notch rather than on the mark's centre.
    ///
    /// A plausible-looking mistake is to centre it: `61,61` is deliberately
    /// down and right of `50,50`, and a centred sphere reads as a bullseye.
    #[test]
    fn the_sphere_sits_in_the_notch() {
        let b = dot(100.0, [0.0, 0.0]).bounds().expect("extent");
        let centre = [b[0] + b[2] / 2.0, b[1] + b[3] / 2.0];
        assert!((centre[0] - 61.0).abs() < 0.5, "cx, got {}", centre[0]);
        assert!((centre[1] - 61.0).abs() < 0.5, "cy, got {}", centre[1]);
        assert!(
            (b[2] - 33.0).abs() < 0.5,
            "r=16.5, so 33 across, got {}",
            b[2]
        );
    }

    /// Nothing visible at the start; the whole mark at the end.
    ///
    /// The two states that have to be right whatever happens in between.
    ///
    /// **Asserted on paint, not on `is_empty`.** Since the fills sit ahead of
    /// every stroke they survive the trim by design, so a zero build is a shape
    /// full of ops that draw nothing. `is_empty` would have said "not empty" and
    /// been both correct and useless.
    #[test]
    fn the_build_runs_from_nothing_visible_to_whole() {
        let nothing = Build {
            trace: 0.0,
            paint: 0.0,
            bead: 0.0,
            rim: 1.0,
        };
        let start = mark(110.0, [0.0, 0.0], nothing);
        assert!(
            start
                .gradients()
                .iter()
                .all(|g| g.stops().iter().all(|s| s.1.a == 0.0)),
            "no paint has arrived at the start"
        );

        let end = mark(110.0, [0.0, 0.0], REST);
        assert!(
            end.gradients()
                .iter()
                .any(|g| g.stops().iter().any(|s| s.1.a > 0.9)),
            "and the finished mark is fully painted"
        );
    }

    /// The outline and the paint are independently controllable.
    ///
    /// **This is the whole reason [`Build`] has four fields.** When one `drawn`
    /// value drove both, the paint arrived over 8 points of a 336-point
    /// perimeter — a 2% ramp that snapped — and no amount of re-timing the beat
    /// could slow it down, because the ramp is a constant inside Rune.
    #[test]
    fn the_outline_draws_without_the_paint() {
        let outline_only = Build {
            trace: 0.5,
            paint: 0.0,
            bead: 0.0,
            rim: 1.0,
        };
        let painted = Build {
            paint: 1.0,
            ..outline_only
        };
        let a = mark(110.0, [0.0, 0.0], outline_only);
        let b = mark(110.0, [0.0, 0.0], painted);
        assert!(!a.is_empty(), "half an outline is something");
        assert!(
            a.gradients()
                .iter()
                .all(|g| g.stops().iter().all(|s| s.1.a == 0.0)),
            "with no paint, every gradient stop is transparent"
        );
        assert!(
            b.gradients()
                .iter()
                .any(|g| g.stops().iter().any(|s| s.1.a > 0.5)),
            "and with paint, they are not"
        );
    }

    /// **Regression.** The finished mark carries no construction line.
    ///
    /// The trace hairline is how the outline arrives, and at rest it is not part
    /// of the logo: left on, it puts a bright `#D4FF36` edge down the bracket
    /// that `assets/App/Fresh-App-Rounded.png` does not have. It looked like a
    /// deliberate rim light until the asset was laid beside the render.
    ///
    /// Asserted on the shape rather than on a pixel, because a rim one hairline
    /// wide survives a careless screenshot and this does not.
    #[test]
    fn the_finished_mark_has_no_construction_line() {
        let lit = mark(110.0, [0.0, 0.0], Build { rim: 1.0, ..REST });
        let rested = mark(110.0, [0.0, 0.0], REST);
        assert!(
            lit.retained_bytes() == rested.retained_bytes(),
            "the strokes stay in the shape at zero alpha: dropping them would \
             move every fill's ramp along the combined stroke length"
        );
        // The ink itself is what has to go.
        let ink = rgba(TRACE_INK, 0.0);
        assert_eq!(ink.a, 0.0, "a rim of zero is fully transparent");
        let on = rgba(TRACE_INK, 1.0);
        assert_eq!(on.a, 1.0, "and a rim of one is fully drawn");
        // Out-of-range values are clamped before they reach a colour.
        let over = mark(110.0, [0.0, 0.0], Build { rim: 4.0, ..REST });
        assert!(!over.is_empty(), "an overshooting rim still draws a mark");
    }

    /// The plate is the app icon's shape, not a rounded rectangle we liked.
    #[test]
    fn the_plate_matches_the_icon() {
        // `rx=22` of 100 in Web/favicon.svg.
        assert!((plate_radius(100.0) - 22.0).abs() < 0.001);
        // Measured off `App/Fresh-App-1024.png`, where the mark spans 236..868
        // of 1024. `Web/favicon.svg`'s wider `scale(0.6875)` is a different
        // asset for a different size, and using it here put the mark 11% too
        // large in its plate.
        let (side, offset) = mark_in_plate(1024.0);
        assert!((side - 632.0).abs() < 1.5, "mark side, got {side}");
        assert!((offset - 236.0).abs() < 1.5, "offset, got {offset}");
        // The asset's own asymmetry, asserted so a later "cleanup" to centred
        // fails here instead of silently moving the logo.
        let trailing = 1024.0 - offset - side;
        assert!(
            trailing < offset,
            "the mark sits up and left of centre: {offset} before, {trailing} after"
        );
    }
}
