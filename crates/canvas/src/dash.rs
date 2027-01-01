//! Dashed and dotted borders: the pattern, before the shader draws it.
//!
//! **The pattern is Chrome's, measured, not the spec's suggestion.** CSS
//! leaves dash geometry to the implementation, so "match the browser we
//! diff against" is the only testable reading. Probed empirically against
//! Chrome 159 (the runs are pinned in the tests below):
//!
//! - **Dashed**: dash length `D = max(2w, 6px)`, nominal gap `G = D - w`.
//!   At width 4 that is the familiar 8 on, 4 off; at width 2 it is 6 on,
//!   4 off, because the 6px floor keeps thin dashes readable.
//! - **Dotted**: **square** dots of side `w` at a nominal gap of `w`. The
//!   spec sketch says round dots; Chrome butt-caps a `[w, w]` dash pattern
//!   and paints squares, confirmed by scanning a width-8 dot row by row.
//! - **The fit**: each side runs the pattern from corner to corner with a
//!   full dash at both ends: `n = round((L + G) / (D + G))` dashes (at
//!   least 2), and the gap stretches to `(L - nD) / (n - 1)`. `L` is the
//!   side's full border-box length. A side too short for two dashes draws
//!   solid, which is also Chrome's degeneracy.
//!
//! The shader (`canvas.wgsl`, the dash section) reruns exactly this
//! arithmetic per fragment in device pixels; it commutes with uniform
//! scaling except the 6px floor, which is a CSS length and scales with the
//! zoom there. This module is the Rust mirror the tests pin, so the two
//! copies cannot drift without a byte-level failure.
//!
//! **The corner cut, stated.** Each side's pattern advances by its axis
//! coordinate, so on a rounded corner the dashes follow the side's axis
//! rather than the arc's length and read slightly stretched where the arc
//! curves away. Chrome strokes the rounded path continuously instead (its
//! corner dashes bend around the curve), so the Chrome-diffed goldens pin
//! the square-cornered form and the rounded form is this documented
//! approximation, exact on every straight run.

/// How a border's line is drawn. `canvas`'s own copy of the triple because
/// this crate knows no documents; the flatten maps `client`'s onto it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StrokeStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

impl StrokeStyle {
    /// The style's word in paint-record row 11 (see `scene::PaintRec`).
    #[must_use]
    pub const fn index(self) -> f32 {
        match self {
            Self::Solid => 0.0,
            Self::Dashed => 1.0,
            Self::Dotted => 2.0,
        }
    }
}

/// One side's fitted pattern: what repeats, and how often.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pattern {
    /// The painted run, px.
    pub dash: f32,
    /// The stretched gap between runs, px.
    pub gap: f32,
    /// How many dashes the side carries; the first starts at the corner
    /// and the last ends at the other one.
    pub count: u32,
}

/// Chrome's fitted dash pattern for one border side, or `None` where the
/// side draws solid (a solid style, or a side too short for two dashes).
/// `width` and `length` in CSS px; the result scales uniformly with them.
#[must_use]
pub fn pattern(width: f32, style: StrokeStyle, length: f32) -> Option<Pattern> {
    if width <= 0.0 || length <= 0.0 {
        return None;
    }
    let (dash, nominal_gap) = match style {
        StrokeStyle::Solid => return None,
        StrokeStyle::Dashed => {
            let dash = (2.0 * width).max(6.0);
            (dash, dash - width)
        }
        StrokeStyle::Dotted => (width, width),
    };
    if length < 2.0 * dash {
        return None;
    }
    // Round half away from zero, which is what the measured counts say
    // Chrome does (a 25.5 became 26); WGSL's round() is half-to-even, so
    // the shader spells this floor(x + 0.5) and so does this.
    let count = ((length + nominal_gap) / (dash + nominal_gap) + 0.5).floor();
    if count < 2.0 {
        return None;
    }
    let gap = (length - count * dash) / (count - 1.0);
    if gap <= 0.0 {
        return None;
    }
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    Some(Pattern {
        dash,
        gap,
        count: count as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fit(width: f32, style: StrokeStyle, length: f32) -> Pattern {
        pattern(width, style, length).expect("a pattern fits")
    }

    /// The empirical table: every row below was read off a Chrome 159
    /// render by scanning the border row for on/off runs. These pin the
    /// period where a pixel diff could blame antialiasing.
    #[test]
    fn the_dashed_pattern_matches_the_measured_chrome_runs() {
        // 4px border on a 200px side: 17 dashes of 8, gaps of exactly 4.
        let p = fit(4.0, StrokeStyle::Dashed, 200.0);
        assert_eq!((p.dash, p.count), (8.0, 17));
        assert!((p.gap - 4.0).abs() < 1e-4);
        // 6px: 11 dashes of 12, gaps stretched to 6.8.
        let p = fit(6.0, StrokeStyle::Dashed, 200.0);
        assert_eq!((p.dash, p.count), (12.0, 11));
        assert!((p.gap - 6.8).abs() < 1e-4);
        // 2px: the 6px floor holds the dash at 6; 20 dashes, gaps 4.21.
        let p = fit(2.0, StrokeStyle::Dashed, 200.0);
        assert_eq!((p.dash, p.count), (6.0, 20));
        assert!((p.gap - 80.0 / 19.0).abs() < 1e-4);
        // 3px sits exactly on the floor: dash 6, gap stretches to 2.82.
        let p = fit(3.0, StrokeStyle::Dashed, 200.0);
        assert_eq!((p.dash, p.count), (6.0, 23));
        assert!((p.gap - 62.0 / 22.0).abs() < 1e-4);
        // The 96px left side at 6px: 6 dashes, gaps 4.8.
        let p = fit(6.0, StrokeStyle::Dashed, 96.0);
        assert_eq!((p.dash, p.count), (12.0, 6));
        assert!((p.gap - 4.8).abs() < 1e-4);
    }

    #[test]
    fn the_dotted_pattern_matches_the_measured_chrome_runs() {
        // 4px dots on 200: 26 dots, gaps 3.84.
        let p = fit(4.0, StrokeStyle::Dotted, 200.0);
        assert_eq!((p.dash, p.count), (4.0, 26));
        assert!((p.gap - 96.0 / 25.0).abs() < 1e-4);
        // And on the 96px side: 13 dots, gaps 3.67, measured not derived.
        let p = fit(4.0, StrokeStyle::Dotted, 96.0);
        assert_eq!((p.dash, p.count), (4.0, 13));
        assert!((p.gap - 44.0 / 12.0).abs() < 1e-4);
        // 3px dots: 34 of them, gaps 2.97.
        let p = fit(3.0, StrokeStyle::Dotted, 200.0);
        assert_eq!((p.dash, p.count), (3.0, 34));
        assert!((p.gap - 98.0 / 33.0).abs() < 1e-4);
    }

    /// The degeneracies draw solid rather than inventing a fraction of a
    /// dash: a solid style, a side shorter than two dashes, and the gap
    /// collapsing to nothing.
    #[test]
    fn too_short_a_side_is_solid() {
        assert_eq!(pattern(4.0, StrokeStyle::Solid, 200.0), None);
        assert_eq!(pattern(4.0, StrokeStyle::Dashed, 10.0), None);
        assert_eq!(pattern(4.0, StrokeStyle::Dotted, 7.0), None);
        assert_eq!(pattern(0.0, StrokeStyle::Dashed, 200.0), None);
    }

    /// The fit is scale-free: doubling width and length doubles the
    /// pattern, which is what lets the shader run it in device pixels.
    #[test]
    fn the_fit_commutes_with_uniform_scale() {
        let one = fit(4.0, StrokeStyle::Dashed, 200.0);
        let two = fit(8.0, StrokeStyle::Dashed, 400.0);
        assert_eq!(two.count, one.count);
        assert!((two.dash - 2.0 * one.dash).abs() < 1e-4);
        assert!((two.gap - 2.0 * one.gap).abs() < 1e-4);
    }
}
