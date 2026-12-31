//! Grid layout's value layer (D-054): the tracks, spans and place-* words
//! the class string carries.
//!
//! Split from `layout.rs` at the 800-line cap, along the seam the feature
//! itself draws: everything here exists only when a frame is a grid, and
//! [`crate::layout::Layout`] holds the fields these types fill. The same
//! rules apply — a pure value layer, no solving, every shape enumerable.

use crate::layout::Layout;

/// One grid axis's explicit tracks.
///
/// Two shapes and no third: `Count` is `grid-cols-3` (repeat(3, 1fr)), and
/// `AutoFit` is the one template the subset admits as an arbitrary value,
/// `grid-cols-[repeat(auto-fit,minmax(Npx,1fr))]`, carried as its minimum
/// width in pixels. Anything else a grid template can say is out of the
/// subset on purpose: an enumerable set of shapes is what keeps the control
/// able to read back what it wrote.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GridTracks {
    /// `grid-cols-N` / `grid-rows-N`: N equal `1fr` tracks.
    Count(u16),
    /// `repeat(auto-fit,minmax(Npx,1fr))`: as many tracks fit at the
    /// minimum, each sharing the leftover equally.
    AutoFit(f32),
}

/// A grid child's span on one axis: `col-span-N`, or `col-span-full`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    Count(u16),
    /// `1 / -1`: every explicit track.
    Full,
}

/// `place-*`'s closed set — both axes at once, which is why `Baseline` is
/// absent: CSS's place shorthands take it only on the align half, and the
/// subset keeps the shorthand whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Start,
    Center,
    End,
    Stretch,
}

impl Place {
    /// The value half of the utility: `place-items-{this}`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Center => "center",
            Self::End => "end",
            Self::Stretch => "stretch",
        }
    }
}

fn place_from(value: &str) -> Option<Place> {
    Some(match value {
        "start" => Place::Start,
        "center" => Place::Center,
        "end" => Place::End,
        "stretch" => Place::Stretch,
        _ => return None,
    })
}

/// The minimum width inside the one accepted grid template,
/// `repeat(auto-fit,minmax(<N>px,1fr))`. Exact shape, no spaces (Tailwind's
/// arbitrary values carry none): anything looser belongs to the parser's
/// reject path, not to a lenient reader.
#[must_use]
pub fn auto_fit_min(inner: &str) -> Option<f32> {
    let n = inner
        .strip_prefix("repeat(auto-fit,minmax(")?
        .strip_suffix("px,1fr))")?;
    let px = n.parse::<f32>().ok()?;
    (px.is_finite() && px > 0.0).then_some(px)
}

/// Absorb one grid stem into `out`. Returns `false` when the stem is not a
/// grid stem, so `layout.rs` falls through to its own families.
pub(crate) fn absorb(out: &mut Layout, stem: &str, value: &str) -> bool {
    match stem {
        "grid-cols" | "grid-rows" => {
            let tracks = if value == "none" {
                None
            } else if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                auto_fit_min(inner).map(GridTracks::AutoFit)
            } else {
                value.parse::<u16>().ok().map(GridTracks::Count)
            };
            if stem == "grid-cols" {
                out.grid_cols = tracks;
            } else {
                out.grid_rows = tracks;
            }
        }
        "col-span" | "row-span" => {
            let span = if value == "full" {
                Some(Span::Full)
            } else {
                value.parse::<u16>().ok().map(Span::Count)
            };
            if stem == "col-span" {
                out.col_span = span;
            } else {
                out.row_span = span;
            }
        }
        "col-start" | "col-end" | "row-start" | "row-end" => {
            // `auto` is the absence of a line, exactly what `None` means.
            let line = value.parse::<i16>().ok();
            match stem {
                "col-start" => out.col_start = line,
                "col-end" => out.col_end = line,
                "row-start" => out.row_start = line,
                _ => out.row_end = line,
            }
        }
        "place-items" | "place-content" | "place-self" => {
            let place = place_from(value);
            match stem {
                "place-items" => out.place_items = place,
                "place-content" => out.place_content = place,
                _ => out.place_self = place,
            }
        }
        _ => return false,
    }
    true
}
