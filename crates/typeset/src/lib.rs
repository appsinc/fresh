//! Text measurement, for every target the document runs on.
//!
//! **A design tool that cannot measure a word cannot lay one out.**
//! `client::layout`'s leaf measurement returned nothing for a `#text` node, so
//! a text layer came out zero high and drew as nothing: the text tool appeared
//! to do nothing at all. This is the half of that which is pure arithmetic.
//!
//! **Pure Rust, no platform font discovery.** `crates/client` compiles to
//! native, browser wasm and Workers wasm (D-027), so asking the operating
//! system for a font is not available on two of the three. The faces are
//! embedded and parsed with `rune-font`, which reads SFNT with no dependency
//! on `rune` itself or on any host API.
//!
//! The three weights are the three the design system defines, and the mono
//! face is the one the artboards set for code and measurements.

pub mod atlas;
pub mod line;
pub mod list;
pub mod raster;

#[cfg(test)]
#[path = "line_tests.rs"]
mod line_tests;

use rune_font::FontRef;

/// Inter, at the weights `--font-weight-*` names.
static INTER_REGULAR: &[u8] = include_bytes!("../assets/Inter-Regular.ttf");
static INTER_MEDIUM: &[u8] = include_bytes!("../assets/Inter-Medium.ttf");
static INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/Inter-SemiBold.ttf");
/// The monospace face, for code and for measurements read a digit at a time.
static MONO_REGULAR: &[u8] = include_bytes!("../assets/IBMPlexMono-Regular.ttf");

/// Which face a run of text is set in.
///
/// **A closed set, like everything else in the subset.** A document naming a
/// font we do not have would lay out one way here and another way in a
/// browser, which is the gap this product exists to close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Face {
    #[default]
    Regular,
    Medium,
    Semibold,
    Mono,
}

impl Face {
    /// The nearest face to a CSS weight, for the UI font.
    #[must_use]
    pub const fn from_weight(weight: u16) -> Self {
        match weight {
            0..=449 => Self::Regular,
            450..=549 => Self::Medium,
            _ => Self::Semibold,
        }
    }

    pub(crate) const fn bytes(self) -> &'static [u8] {
        match self {
            Self::Regular => INTER_REGULAR,
            Self::Medium => INTER_MEDIUM,
            Self::Semibold => INTER_SEMIBOLD,
            Self::Mono => MONO_REGULAR,
        }
    }
}

/// How big a run of text is, in points, at `size`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    pub width: f32,
    /// Ascender to descender, which is the box a line occupies.
    pub height: f32,
    /// The baseline's offset from the top of that box.
    pub baseline: f32,
}

/// Measure one line.
///
/// **Advance widths, not outline bounds.** A word's width is where the next
/// word starts, which is the sum of the advances; the ink's bounding box is
/// narrower and would make every run of text slightly too small, in a way that
/// compounds down a column.
///
/// Returns `None` only when the embedded face fails to parse, which would be a
/// corrupt build rather than a case to handle.
#[must_use]
pub fn measure(text: &str, face: Face, size: f32) -> Option<Extent> {
    let font = FontRef::from_data(face.bytes()).ok()?;
    let cmap = font.cmap().ok()?;
    let metrics = font.scaled_metrics(Some(size), &[]);

    let mut width = 0.0;
    for ch in text.chars() {
        let gid = cmap.map_codepoint(ch as u32).unwrap_or_default();
        width += font.advance_width(gid, Some(size), &[]).unwrap_or(0.0);
    }
    Some(Extent {
        width,
        height: metrics.ascent - metrics.descent,
        baseline: metrics.ascent,
    })
}

/// The face a `--font-*` family value resolves to on this machine, or `None`
/// when this build embeds nothing that can honestly draw it.
///
/// **`None` is a signal, never a silent fallback.** The caller substitutes
/// [`Face::Regular`] and *says so* (in the font dropdown and on the node)
/// because a document naming a family we lack must look different from one
/// naming a family we have (`0044`, missing-font handling).
///
/// Matching is deliberately loose: the value is CSS (`"Inter", sans-serif`),
/// and any monospace family takes the embedded mono face the way `--font-mono`
/// always has.
#[must_use]
pub fn family(value: &str) -> Option<Face> {
    let lower = value.to_lowercase();
    if lower.contains("mono") {
        Some(Face::Mono)
    } else if lower.contains("inter") {
        Some(Face::Regular)
    } else {
        None
    }
}

/// The parsed face, for a caller walking a string glyph by glyph.
///
/// Returned rather than kept, because `FontRef` borrows the embedded bytes and
/// those are `'static`: there is nothing to cache and nothing to own.
#[must_use]
pub fn face_of(face: Face) -> Option<FontRef<'static>> {
    FontRef::from_data(face.bytes()).ok()
}

/// How far the baseline sits below the top of a line box.
///
/// **This is what makes text sit inside the box the layout gave it.** Drawing
/// from the top instead puts every line a full ascent too high, which reads as
/// text escaping its frame.
#[must_use]
pub fn ascent(face: Face, size: f32) -> f32 {
    face_of(face).map_or(size * 0.8, |font| {
        font.scaled_metrics(Some(size), &[]).ascent
    })
}

/// The line box for a face at a size, with no text in it.
///
/// **An empty text layer still has a height**, which is what stops a new text
/// node from being a zero-high row you cannot see or click.
#[must_use]
pub fn line_height(face: Face, size: f32) -> f32 {
    measure("", face, size).map_or(size * 1.2, |e| e.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_wider_than_a_letter() {
        let one = measure("i", Face::Regular, 16.0).expect("the face parses");
        let many = measure("Hello world", Face::Regular, 16.0).expect("the face parses");
        assert!(many.width > one.width * 5.0, "{many:?} vs {one:?}");
    }

    #[test]
    fn width_scales_with_size() {
        let small = measure("Checkout", Face::Regular, 12.0).expect("parses");
        let big = measure("Checkout", Face::Regular, 24.0).expect("parses");
        let ratio = big.width / small.width;
        assert!(
            (ratio - 2.0).abs() < 0.08,
            "doubling the size about doubles the width; got {ratio}",
        );
    }

    #[test]
    fn a_line_has_a_height_before_it_has_any_text() {
        let h = line_height(Face::Regular, 16.0);
        assert!(
            h > 16.0 && h < 32.0,
            "a 16pt line is about 19pt tall; got {h}"
        );
    }

    /// **The mono face is actually monospaced**, which is the only property
    /// anything reads it for: a column of digits has to line up.
    #[test]
    fn the_mono_face_advances_evenly() {
        let i = measure("iiii", Face::Mono, 14.0).expect("parses");
        let m = measure("mmmm", Face::Mono, 14.0).expect("parses");
        assert!(
            (i.width - m.width).abs() < 0.01,
            "monospace: {} vs {}",
            i.width,
            m.width,
        );
    }

    /// A heavier face is not narrower than a lighter one at the same size.
    #[test]
    fn weight_does_not_shrink_a_word() {
        let regular = measure("Order summary", Face::Regular, 16.0).expect("parses");
        let semibold = measure("Order summary", Face::Semibold, 16.0).expect("parses");
        assert!(
            semibold.width >= regular.width - 0.5,
            "{semibold:?} {regular:?}"
        );
    }

    #[test]
    fn weights_map_to_the_design_systems_three() {
        assert_eq!(Face::from_weight(400), Face::Regular);
        assert_eq!(Face::from_weight(500), Face::Medium);
        assert_eq!(Face::from_weight(600), Face::Semibold);
    }
}
