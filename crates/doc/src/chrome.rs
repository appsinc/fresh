//! Editor chrome the document carries: ruler guides and layout grids.
//!
//! D-103 puts both on the tree as ordinary properties, carried by the same
//! CRDT ops as every other edit, so they sync, merge offline, version, and
//! read over MCP without a new surface. Guides live on the **page** node as
//! `prop:guides`; a layout grid lives on the **frame** it decorates as
//! `prop:layout-grid`, so it travels with the frame when it is copied.
//!
//! In printed JSX each serialises as a `data-*` attribute (`data-guides`,
//! `data-layout-grid`): valid JSX a browser ignores, so the
//! design-file-is-JSX promise holds and a hand edit round-trips. The names
//! `guides` and `layout-grid` are therefore **reserved** on host elements:
//! a hand-written `<div guides="...">` round-trips to `data-guides`.
//!
//! # The guides grammar (D-103)
//!
//! Space-separated, axis-prefixed integers in page coordinates:
//!
//! ```text
//! v204 h128 v396
//! ```
//!
//! `v` is a vertical guide (a constant x), `h` a horizontal one (a constant
//! y). Parsing is lenient: a malformed token is skipped rather than nuking
//! the rest, because the value is hand-editable JSX and one typo should not
//! delete every guide on the page. Order is preserved; printing is
//! canonical (single spaces, no padding).
//!
//! # The layout-grid grammar
//!
//! One or more grids, comma-separated. Each grid is space-separated
//! `key:value` tokens whose first token names the kind:
//!
//! ```text
//! cols:12 gutter:20 margin:0 color:#FF00001A
//! rows:6 gutter:20 margin:0 color:#FF00001A
//! grid:8 color:#FF00001A
//! ```
//!
//! `cols`/`rows` take `gutter` and `margin` (px); `grid` is the uniform
//! lattice and takes only its cell size. `color` is `#RRGGBB` (opaque) or
//! `#RRGGBBAA`. Omitted fields take the defaults ([`GUTTER`], [`MARGIN`],
//! [`COLOUR`]); canonical printing writes every applicable field, eight hex
//! digits, uppercase. Parsing is lenient the same way the guides' is: a
//! grid whose kind token is unreadable is skipped, an unreadable field in a
//! readable grid takes its default. Values clamp to the documented ranges
//! rather than erroring, and nothing here panics on any input.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The property name guides live under on the page node (after `prop:`).
pub const GUIDES_PROP: &str = "guides";
/// The property name a frame's layout grids live under (after `prop:`).
pub const LAYOUT_GRID_PROP: &str = "layout-grid";

/// The `data-*` spelling a chrome or prototype prop prints as in JSX.
#[must_use]
pub fn data_attribute(prop: &str) -> Option<&'static str> {
    match prop {
        GUIDES_PROP => Some("data-guides"),
        LAYOUT_GRID_PROP => Some("data-layout-grid"),
        crate::proto::INTERACTIONS_PROP => Some("data-interactions"),
        crate::proto::FIXED_PROP => Some("data-fixed"),
        _ => None,
    }
}

/// The chrome or prototype prop a `data-*` attribute parses to.
#[must_use]
pub fn prop_of_attribute(attribute: &str) -> Option<&'static str> {
    match attribute {
        "data-guides" => Some(GUIDES_PROP),
        "data-layout-grid" => Some(LAYOUT_GRID_PROP),
        "data-interactions" => Some(crate::proto::INTERACTIONS_PROP),
        "data-fixed" => Some(crate::proto::FIXED_PROP),
        _ => None,
    }
}

/// Which axis a guide crosses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// A constant x: the line runs down the page. Prefix `v`.
    Vertical,
    /// A constant y: the line runs across the page. Prefix `h`.
    Horizontal,
}

/// One ruler guide, in page coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guide {
    pub axis: Axis,
    pub at: i32,
}

/// Parse a `prop:guides` value. Lenient: malformed tokens are skipped.
#[must_use]
pub fn parse_guides(value: &str) -> Vec<Guide> {
    value
        .split_whitespace()
        .filter_map(|token| {
            let (axis, rest) = match token.split_at_checked(1)? {
                ("v", rest) => (Axis::Vertical, rest),
                ("h", rest) => (Axis::Horizontal, rest),
                _ => return None,
            };
            rest.parse().ok().map(|at| Guide { axis, at })
        })
        .collect()
}

/// The canonical `prop:guides` value. Empty for no guides, which callers
/// should write as a property removal rather than an empty string.
#[must_use]
pub fn print_guides(guides: &[Guide]) -> String {
    let tokens: Vec<String> = guides
        .iter()
        .map(|guide| {
            let prefix = match guide.axis {
                Axis::Vertical => 'v',
                Axis::Horizontal => 'h',
            };
            format!("{prefix}{}", guide.at)
        })
        .collect();
    tokens.join(" ")
}

/// What a layout grid is a grid *of*.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridKind {
    /// Vertical columns across the frame's width.
    Columns(u16),
    /// Horizontal rows down the frame's height.
    Rows(u16),
    /// A uniform square lattice, by cell size in px.
    Uniform(u16),
}

/// One layout grid on a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutGrid {
    pub kind: GridKind,
    /// Space between columns or rows, px. Meaningless for [`GridKind::Uniform`].
    pub gutter: u16,
    /// Inset from the frame's edges, px. Meaningless for [`GridKind::Uniform`].
    pub margin: u16,
    /// Straight RGBA, each 0..=255.
    pub colour: [u8; 4],
}

/// The default gutter, px. Figma's columns default.
pub const GUTTER: u16 = 20;
/// The default margin, px.
pub const MARGIN: u16 = 0;
/// The default overlay colour: red at 10%, the convention every tool uses.
pub const COLOUR: [u8; 4] = [0xFF, 0x00, 0x00, 0x1A];

/// The documented clamps, so a hand-edited value cannot ask for a million
/// columns and stall the renderer.
const MAX_COUNT: u16 = 100;
const MAX_SIZE: u16 = 512;
const MAX_LENGTH: u16 = 1000;

impl LayoutGrid {
    /// A fresh grid of `kind` with every other field at its default.
    #[must_use]
    pub const fn new(kind: GridKind) -> Self {
        Self {
            kind,
            gutter: GUTTER,
            margin: MARGIN,
            colour: COLOUR,
        }
    }
}

/// Parse a `prop:layout-grid` value. Lenient, clamped, never panics.
#[must_use]
pub fn parse_layout_grids(value: &str) -> Vec<LayoutGrid> {
    value.split(',').filter_map(parse_grid).collect()
}

fn parse_grid(entry: &str) -> Option<LayoutGrid> {
    let mut tokens = entry.split_whitespace();
    let (key, count) = tokens.next()?.split_once(':')?;
    let kind = match key {
        "cols" => GridKind::Columns(parse_clamped(count, 1, MAX_COUNT)?),
        "rows" => GridKind::Rows(parse_clamped(count, 1, MAX_COUNT)?),
        "grid" => GridKind::Uniform(parse_clamped(count, 1, MAX_SIZE)?),
        _ => return None,
    };
    let mut grid = LayoutGrid::new(kind);
    for token in tokens {
        // An unreadable field takes its default; the grid survives.
        let Some((key, value)) = token.split_once(':') else {
            continue;
        };
        match key {
            "gutter" => {
                if let Some(px) = parse_clamped(value, 0, MAX_LENGTH) {
                    grid.gutter = px;
                }
            }
            "margin" => {
                if let Some(px) = parse_clamped(value, 0, MAX_LENGTH) {
                    grid.margin = px;
                }
            }
            "color" => {
                if let Some(rgba) = parse_colour(value) {
                    grid.colour = rgba;
                }
            }
            _ => {}
        }
    }
    Some(grid)
}

fn parse_clamped(value: &str, min: u16, max: u16) -> Option<u16> {
    // Parse wide then clamp, so "70000" is a clamped value rather than a
    // dropped one: the author plainly wanted "a lot", not "none".
    value.parse::<u64>().ok().map(|n| {
        let n = n.min(u64::from(max));
        (n as u16).max(min)
    })
}

/// `#RRGGBB` (opaque) or `#RRGGBBAA`, case-insensitive.
fn parse_colour(value: &str) -> Option<[u8; 4]> {
    let hex = value.strip_prefix('#')?;
    let byte = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
    match hex.len() {
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 0xFF]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
        _ => None,
    }
}

/// The canonical `prop:layout-grid` value: every applicable field, eight
/// uppercase hex digits, grids joined by `, `.
#[must_use]
pub fn print_layout_grids(grids: &[LayoutGrid]) -> String {
    let entries: Vec<String> = grids
        .iter()
        .map(|grid| {
            let colour = format!(
                "#{:02X}{:02X}{:02X}{:02X}",
                grid.colour[0], grid.colour[1], grid.colour[2], grid.colour[3]
            );
            match grid.kind {
                GridKind::Columns(n) => format!(
                    "cols:{n} gutter:{} margin:{} color:{colour}",
                    grid.gutter, grid.margin
                ),
                GridKind::Rows(n) => format!(
                    "rows:{n} gutter:{} margin:{} color:{colour}",
                    grid.gutter, grid.margin
                ),
                GridKind::Uniform(px) => format!("grid:{px} color:{colour}"),
            }
        })
        .collect();
    entries.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn guides_parse_the_decision_record_example() {
        let guides = parse_guides("v204 h128 v396");
        assert_eq!(
            guides,
            vec![
                Guide {
                    axis: Axis::Vertical,
                    at: 204
                },
                Guide {
                    axis: Axis::Horizontal,
                    at: 128
                },
                Guide {
                    axis: Axis::Vertical,
                    at: 396
                },
            ]
        );
    }

    #[test]
    fn guides_round_trip_canonically() {
        for value in ["v204 h128 v396", "v0", "h-32 v17", ""] {
            let parsed = parse_guides(value);
            let printed = print_guides(&parsed);
            assert_eq!(parse_guides(&printed), parsed, "{value:?}");
            // And printing is idempotent: canonical in, identical out.
            assert_eq!(print_guides(&parse_guides(&printed)), printed);
        }
    }

    #[test]
    fn a_malformed_guide_token_is_skipped_not_fatal() {
        // One typo must not delete the other guides on the page.
        let guides = parse_guides("v204 x12 h bogus v1.5 h128");
        assert_eq!(
            guides,
            vec![
                Guide {
                    axis: Axis::Vertical,
                    at: 204
                },
                Guide {
                    axis: Axis::Horizontal,
                    at: 128
                },
            ]
        );
    }

    #[test]
    fn guides_never_panic_on_junk() {
        for junk in ["", " ", "vv11 hh", "v99999999999999999999", "日本語", "v-"] {
            let _ = parse_guides(junk);
        }
    }

    #[test]
    fn layout_grid_parses_the_documented_example() {
        let grids = parse_layout_grids("cols:12 gutter:24 margin:32 color:#FF000019");
        assert_eq!(
            grids,
            vec![LayoutGrid {
                kind: GridKind::Columns(12),
                gutter: 24,
                margin: 32,
                colour: [0xFF, 0, 0, 0x19],
            }]
        );
    }

    #[test]
    fn layout_grid_defaults_fill_omitted_fields() {
        assert_eq!(
            parse_layout_grids("rows:6"),
            vec![LayoutGrid::new(GridKind::Rows(6))]
        );
        // A six-digit colour is opaque, as it is everywhere else in CSS.
        let grids = parse_layout_grids("grid:8 color:#2563EB");
        assert_eq!(grids[0].colour, [0x25, 0x63, 0xEB, 0xFF]);
    }

    #[test]
    fn layout_grids_round_trip_canonically() {
        for value in [
            "cols:12 gutter:24 margin:32 color:#FF000019",
            "rows:6, grid:8",
            "grid:4 color:#2563EB",
            "cols:1",
        ] {
            let parsed = parse_layout_grids(value);
            let printed = print_layout_grids(&parsed);
            assert_eq!(parse_layout_grids(&printed), parsed, "{value:?}");
            assert_eq!(print_layout_grids(&parse_layout_grids(&printed)), printed);
        }
    }

    #[test]
    fn layout_grid_clamps_rather_than_errors() {
        let grids = parse_layout_grids("cols:70000 gutter:99999");
        assert_eq!(grids[0].kind, GridKind::Columns(100));
        assert_eq!(grids[0].gutter, 1000);
        // Zero columns is one column: a grid of nothing is not a grid.
        assert_eq!(
            parse_layout_grids("cols:0")[0].kind,
            GridKind::Columns(1),
            "zero clamps up"
        );
    }

    #[test]
    fn a_bad_grid_is_skipped_and_a_bad_field_defaults() {
        let grids = parse_layout_grids("wat:9, cols:3 gutter:soup color:#XYZ, grid:8");
        assert_eq!(grids.len(), 2);
        assert_eq!(grids[0].kind, GridKind::Columns(3));
        assert_eq!(grids[0].gutter, GUTTER, "unreadable gutter defaults");
        assert_eq!(grids[0].colour, COLOUR, "unreadable colour defaults");
        assert_eq!(grids[1].kind, GridKind::Uniform(8));
    }

    #[test]
    fn layout_grids_never_panic_on_junk() {
        for junk in ["", ",,,", "cols:", ":::", "grid:∞", "cols:12 color:#"] {
            let _ = parse_layout_grids(junk);
        }
    }

    #[test]
    fn the_chrome_props_map_to_data_attributes_both_ways() {
        assert_eq!(data_attribute("guides"), Some("data-guides"));
        assert_eq!(prop_of_attribute("data-guides"), Some("guides"));
        assert_eq!(data_attribute("layout-grid"), Some("data-layout-grid"));
        assert_eq!(prop_of_attribute("data-layout-grid"), Some("layout-grid"));
        assert_eq!(data_attribute("title"), None);
        assert_eq!(prop_of_attribute("data-anything-else"), None);
    }
}
