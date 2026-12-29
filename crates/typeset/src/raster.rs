//! Turning a glyph outline into coverage, so the canvas can draw a word.
//!
//! **A scanline fill, not a dependency.** `rune-text-raster` does this and
//! more, but it pulls in `rune-image`, `rune-svg`, `rune-shape` and a file
//! watcher for a job that is a hundred lines of well-understood arithmetic.
//! Keeping it here also keeps `typeset` portable, which is the whole reason
//! this crate exists.
//!
//! The algorithm is the standard one: flatten curves to line segments,
//! accumulate coverage per scanline sample, and resolve with the non-zero
//! winding rule. Antialiasing comes from sampling each row [`SAMPLES`] times,
//! which is what stops stems from crawling as text moves.

use rune_font::{FontRef, GlyphId, GlyphScratch, OutlineSink};

/// Vertical samples per pixel row.
///
/// **Four, which is where the curve flattens.** At one the diagonals stair-step
/// visibly at text sizes; at eight the difference from four is not visible and
/// the cost is double. This is the usual compromise and it is a compromise, so
/// it is named rather than inlined.
const SAMPLES: usize = 4;

/// How finely a curve is broken into lines, in pixels of chord error.
const FLATNESS: f32 = 0.15;

/// One glyph's coverage, and where it sits relative to the pen.
#[derive(Debug, Clone)]
pub struct Coverage {
    /// 8-bit coverage, `width * height` of it, row major, top row first.
    pub alpha: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Offset from the pen to the bitmap's left edge, in pixels.
    pub left: i32,
    /// The bitmap's top edge, measured *up* from the baseline, the way font
    /// metrics are written.
    pub top: i32,
}

/// Collects a scaled outline as line segments in device pixels.
struct Flattener {
    edges: Vec<[f32; 4]>,
    start: (f32, f32),
    at: (f32, f32),
    min: (f32, f32),
    max: (f32, f32),
}

impl Flattener {
    const fn new() -> Self {
        Self {
            edges: Vec::new(),
            start: (0.0, 0.0),
            at: (0.0, 0.0),
            min: (f32::MAX, f32::MAX),
            max: (f32::MIN, f32::MIN),
        }
    }

    fn edge(&mut self, to: (f32, f32)) {
        // A horizontal edge crosses no scanline and would divide by zero.
        if (self.at.1 - to.1).abs() > f32::EPSILON {
            self.edges.push([self.at.0, self.at.1, to.0, to.1]);
        }
        self.at = to;
        self.see(to);
    }

    fn see(&mut self, p: (f32, f32)) {
        self.min.0 = self.min.0.min(p.0);
        self.min.1 = self.min.1.min(p.1);
        self.max.0 = self.max.0.max(p.0);
        self.max.1 = self.max.1.max(p.1);
    }

    /// How many segments a curve spanning `span` pixels needs to stay within
    /// [`FLATNESS`].
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 1..=64 immediately"
    )]
    fn steps(span: f32) -> usize {
        ((span / FLATNESS).sqrt().ceil() as usize).clamp(1, 64)
    }
}

impl OutlineSink for Flattener {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        self.start = (x, y);
        self.see((x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.edge((x, y));
    }

    #[expect(clippy::cast_precision_loss, reason = "step counts are small")]
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let from = self.at;
        let span = (cx - from.0).abs() + (cy - from.1).abs() + (x - cx).abs() + (y - cy).abs();
        let n = Self::steps(span);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.edge((
                u.mul_add(u * from.0, 2.0 * u * t * cx) + t * t * x,
                u.mul_add(u * from.1, 2.0 * u * t * cy) + t * t * y,
            ));
        }
    }

    #[expect(clippy::cast_precision_loss, reason = "step counts are small")]
    fn curve_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        let from = self.at;
        let span = (c1x - from.0).abs() + (c1y - from.1).abs() + (x - c2x).abs() + (y - c2y).abs();
        let n = Self::steps(span);
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let (uu, tt) = (u * u, t * t);
            self.edge((
                uu.mul_add(u * from.0, 3.0 * uu * t * c1x)
                    + 3.0f32.mul_add(u * tt * c2x, tt * t * x),
                uu.mul_add(u * from.1, 3.0 * uu * t * c1y)
                    + 3.0f32.mul_add(u * tt * c2y, tt * t * y),
            ));
        }
    }

    fn close(&mut self) {
        let start = self.start;
        self.edge(start);
    }
}

/// Rasterize one glyph at `size` points.
///
/// Returns `None` for a glyph with no ink, which is a space, and every
/// character the face does not have.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "bitmap sizes are bounded and checked below"
)]
pub fn rasterize(font: &FontRef<'_>, gid: GlyphId, size: f32) -> Option<Coverage> {
    let upem = f32::from(font.head().ok()?.units_per_em);
    if upem <= 0.0 {
        return None;
    }
    let scale = size / upem;

    let mut flat = Flattener::new();
    let mut scratch = GlyphScratch::new();
    font.outline_glyph_scaled(gid, &[], scale, &mut scratch, &mut flat)
        .ok()?;
    if flat.edges.is_empty() {
        return None;
    }

    // The bitmap covers the ink, padded a pixel so edge antialiasing is not
    // clipped.
    let x0 = flat.min.0.floor() - 1.0;
    let y1 = flat.max.1.ceil() + 1.0;
    let width = (flat.max.0.ceil() + 1.0 - x0) as u32;
    let height = (y1 - (flat.min.1.floor() - 1.0)) as u32;
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return None;
    }

    let mut alpha = vec![0u8; (width * height) as usize];
    let mut crossings: Vec<(f32, f32)> = Vec::new();
    let mut acc = vec![0f32; width as usize];
    for row in 0..height {
        acc.fill(0.0);
        for sample in 0..SAMPLES {
            // **Outlines are y-up; the bitmap is y-down.** Getting this
            // backwards draws every glyph upside down, which is obvious at a
            // glance and invisible to any numeric assertion.
            let y = y1 - (row as f32 + (sample as f32 + 0.5) / SAMPLES as f32);
            crossings.clear();
            for e in &flat.edges {
                let (ax, ay, bx, by) = (e[0], e[1], e[2], e[3]);
                let (lo, hi) = if ay < by { (ay, by) } else { (by, ay) };
                if y < lo || y >= hi {
                    continue;
                }
                let t = (y - ay) / (by - ay);
                // Winding: +1 for an upward edge, -1 for a downward one.
                crossings.push((t.mul_add(bx - ax, ax), if by > ay { 1.0 } else { -1.0 }));
            }
            if crossings.len() < 2 {
                continue;
            }
            crossings.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(core::cmp::Ordering::Equal));

            // Non-zero winding: inside wherever the running sum is not zero.
            let mut winding = 0.0;
            for pair in crossings.windows(2) {
                winding += pair[0].1;
                if winding.abs() < 0.5 {
                    continue;
                }
                span(&mut acc, pair[0].0 - x0, pair[1].0 - x0);
            }
        }
        let base = (row * width) as usize;
        for (i, value) in acc.iter().enumerate() {
            alpha[base + i] = (value / SAMPLES as f32 * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }

    Some(Coverage {
        alpha,
        width,
        height,
        left: x0 as i32,
        top: y1 as i32,
    })
}

/// Add one sample row's coverage between two x positions, weighting the
/// partial pixel at each end by how much of it the span covers.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "clamped to the accumulator's bounds"
)]
fn span(acc: &mut [f32], sx: f32, ex: f32) {
    let (sx, ex) = (sx.max(0.0), ex.min(acc.len() as f32));
    if ex <= sx {
        return;
    }
    let first = sx.floor() as usize;
    let last = (ex.ceil() as usize).min(acc.len());
    for (i, cell) in acc.iter_mut().enumerate().take(last).skip(first) {
        let left = (i as f32).max(sx);
        let right = ((i + 1) as f32).min(ex);
        if right > left {
            *cell += right - left;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Face;

    fn glyph(ch: char, size: f32) -> Coverage {
        let font = FontRef::from_data(Face::Regular.bytes()).expect("the face parses");
        let gid = font
            .cmap()
            .expect("a cmap")
            .map_codepoint(ch as u32)
            .expect("the face has it");
        rasterize(&font, gid, size).expect("the glyph has ink")
    }

    /// A rendered glyph has ink in it, and not everywhere.
    ///
    /// **Both halves matter.** A rasterizer that filled the whole box would
    /// pass "has ink" and draw solid rectangles where the letters should be,
    /// which is a failure mode you only catch by asking for the other side.
    #[test]
    fn a_glyph_is_partly_inked() {
        let o = glyph('o', 48.0);
        let total = o.alpha.len();
        let inked = o.alpha.iter().filter(|a| **a > 8).count();
        assert!(
            inked > total / 10,
            "an o is more than a tenth ink: {inked}/{total}"
        );
        assert!(
            inked < total * 9 / 10,
            "an o is not a solid block: {inked}/{total}"
        );
    }

    /// The counter of an `o` is hollow.
    ///
    /// **This is the non-zero winding rule working.** Fill the outline without
    /// it and the hole closes up: every `o`, `e`, `a` and `p` becomes a blob,
    /// which is exactly what a naive scanline fill produces.
    #[test]
    fn an_o_has_a_hole_in_the_middle() {
        let o = glyph('o', 64.0);
        let middle = (o.height / 2 * o.width + o.width / 2) as usize;
        assert!(
            o.alpha[middle] < 32,
            "the centre of an o is background, not ink: {}",
            o.alpha[middle],
        );
    }

    /// The glyph is the right way up.
    ///
    /// **Outlines are y-up and bitmaps are y-down.** Getting it backwards
    /// renders every glyph upside down, which no assertion about how much ink
    /// there is would notice. A capital `T`'s widest row is its bar, and the
    /// bar is at the top.
    ///
    /// The first version of this compared ink at `height/6` against `5*height/6`
    /// and failed with the two exactly equal: at 64pt both of those rows land
    /// on the stem. Finding the widest row asks the question properly.
    #[test]
    fn a_t_is_widest_at_the_top() {
        let t = glyph('T', 64.0);
        let row_ink = |row: u32| -> u32 {
            (0..t.width)
                .map(|x| u32::from(t.alpha[(row * t.width + x) as usize]))
                .sum()
        };
        let widest = (0..t.height).max_by_key(|row| row_ink(*row)).expect("rows");
        assert!(
            widest < t.height / 3,
            "the bar is in the top third: widest row {widest} of {}",
            t.height,
        );
        // And the stem is much narrower than the bar, so this really is a T.
        assert!(
            row_ink(widest) > row_ink(t.height * 3 / 4) * 3,
            "the bar is far wider than the stem",
        );
    }

    /// A bigger size makes a bigger bitmap.
    #[test]
    fn size_scales_the_bitmap() {
        let small = glyph('H', 16.0);
        let big = glyph('H', 64.0);
        assert!(big.width > small.width * 2 && big.height > small.height * 2);
    }

    /// A space has no ink, and says so rather than returning an empty bitmap.
    #[test]
    fn a_space_rasterizes_to_nothing() {
        let font = FontRef::from_data(Face::Regular.bytes()).expect("parses");
        let gid = font
            .cmap()
            .expect("a cmap")
            .map_codepoint(' ' as u32)
            .expect("the face has a space");
        assert!(rasterize(&font, gid, 32.0).is_none());
    }
}
