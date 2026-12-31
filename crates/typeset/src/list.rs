//! List markers: discs and ordinals as real ink (0045).
//!
//! The `list-disc` / `list-decimal` classes make every paragraph of a text
//! node an item, and each item's first line carries a marker: a bullet or a
//! number-with-period from the same face as the text. The geometry lives
//! here and in [`crate::line::flow`], so the measure, the canvas flatten and
//! the export all agree about where a marker sits.
//!
//! **The approximations, stated.** Chrome's UA sheet indents a whole list
//! with `padding-inline-start: 40px` on the `ul`/`ol`; our text node has no
//! UA padding, so the gutter is the widest marker's own advance plus a gap
//! of **0.5em**, which approximates where Chrome's marker ends relative to
//! the text (about 0.4em before it at default sizes). Ordinal markers share
//! one right-aligned column sized by the widest ordinal, Chrome's outside
//! behaviour; for `list-inside` Chrome lets each item's text start drift
//! with its marker's width, while ours keeps the one shared slot so wrapped
//! items align. Outside markers stay pinned at the box's left edge whatever
//! `text-align` says, as Chrome pins them to the line box start. Markers are
//! measured and drawn without letter-spacing or figure features: they are
//! one or two glyphs of chrome, not a run of text.

use rune_font::{Cmap, FontRef};

use crate::face_of;
use crate::line::{Options, PlacedGlyph};

/// Which marker each paragraph gets: `list-none`'s absence, `list-disc`'s
/// bullet, or `list-decimal`'s ordinal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Marker {
    #[default]
    None,
    Disc,
    Decimal,
}

/// A text node's list facts, read from its classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct List {
    pub marker: Marker,
    /// `list-inside`: the marker flows with the first line instead of
    /// hanging in the gutter. The default is `list-outside`, as in CSS.
    pub inside: bool,
}

impl List {
    /// No list at all: what every non-list run carries.
    pub const NONE: Self = Self {
        marker: Marker::None,
        inside: false,
    };
}

/// The gap between a marker's end and the text it labels, px.
#[must_use]
pub(crate) fn gap(size: f32) -> f32 {
    size * 0.5
}

/// The marker string for item `item` (zero-based), or `None` for no list.
#[must_use]
pub(crate) fn marker_text(marker: Marker, item: usize) -> Option<String> {
    match marker {
        Marker::None => None,
        Marker::Disc => Some("\u{2022}".to_owned()),
        Marker::Decimal => Some(format!("{}.", item + 1)),
    }
}

/// The hanging gutter an outside list reserves left of every line, px.
/// Zero for no list and for `list-inside`.
#[must_use]
pub fn gutter(text: &str, options: &Options) -> f32 {
    if options.list.inside {
        return 0.0;
    }
    slot_width(text, options)
}

/// The inline slot an inside list opens at each item's first line, px.
/// Zero for no list and for `list-outside`.
#[must_use]
pub fn slot(text: &str, options: &Options) -> f32 {
    if !options.list.inside {
        return 0.0;
    }
    slot_width(text, options)
}

/// The widest marker's advance plus the gap: what both gutter and slot are.
fn slot_width(text: &str, options: &Options) -> f32 {
    if options.list.marker == Marker::None {
        return 0.0;
    }
    // The widest ordinal is the last one: "10." is wider than "9.".
    let last = text.split('\n').count().saturating_sub(1);
    let Some(widest) = marker_text(options.list.marker, last) else {
        return 0.0;
    };
    let Some(font) = face_of(options.face) else {
        return 0.0;
    };
    let Ok(cmap) = font.cmap() else {
        return 0.0;
    };
    marker_width(&font, &cmap, &widest, options.size) + gap(options.size)
}

/// A marker string's advance, px. No tracking, no figure features: see the
/// module docs.
fn marker_width(font: &FontRef<'_>, cmap: &Cmap<'_>, marker: &str, size: f32) -> f32 {
    marker
        .chars()
        .map(|ch| {
            let gid = cmap.map_codepoint(ch as u32).unwrap_or_default();
            font.advance_width(gid, Some(size), &[]).unwrap_or(0.0)
        })
        .sum()
}

/// Place one marker's glyphs right-aligned so the string ends at `end_x`,
/// on `baseline`. Pushed straight into the flow's glyph list, so a marker
/// is ordinary ink: same atlas, same quads, same fill.
pub(crate) fn place_marker(
    font: &FontRef<'_>,
    cmap: &Cmap<'_>,
    marker: &str,
    size: f32,
    end_x: f32,
    baseline: f32,
    out: &mut Vec<PlacedGlyph>,
) {
    let width = marker_width(font, cmap, marker, size);
    let mut pen = end_x - width;
    for ch in marker.chars() {
        let gid = cmap.map_codepoint(ch as u32).unwrap_or_default();
        out.push(PlacedGlyph {
            gid: gid.0,
            x: pen,
            baseline,
        });
        pen += font.advance_width(gid, Some(size), &[]).unwrap_or(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Face;
    use crate::line::{self, Align, Decorations, Options, VAlign};

    const DISC: List = List {
        marker: Marker::Disc,
        inside: false,
    };
    const DISC_INSIDE: List = List {
        marker: Marker::Disc,
        inside: true,
    };
    const DECIMAL: List = List {
        marker: Marker::Decimal,
        inside: false,
    };

    fn opts(list: List) -> Options {
        Options {
            list,
            ..Options::new(Face::Regular, 16.0)
        }
    }

    fn flow_of(text: &str, list: List, wrap: Option<f32>) -> line::Flow {
        line::flow(
            text,
            &opts(list),
            wrap,
            300.0,
            200.0,
            Align::Left,
            VAlign::Top,
            Decorations::default(),
        )
    }

    fn gid_of(ch: char) -> u16 {
        crate::face_of(Face::Regular)
            .expect("the face parses")
            .cmap()
            .expect("a cmap")
            .map_codepoint(ch as u32)
            .expect("mapped")
            .0
    }

    /// Every paragraph is an item: two paragraphs, two bullets, and the
    /// bullet is the face's own U+2022, not a drawn circle.
    #[test]
    fn a_disc_list_marks_every_paragraph() {
        let plain = flow_of("One\nTwo", List::NONE, None);
        let listed = flow_of("One\nTwo", DISC, None);
        assert_eq!(listed.glyphs.len(), plain.glyphs.len() + 2);
        let bullet = gid_of('\u{2022}');
        let bullets: Vec<_> = listed.glyphs.iter().filter(|g| g.gid == bullet).collect();
        assert_eq!(bullets.len(), 2, "one marker per paragraph");
        assert!(
            bullets[1].baseline > bullets[0].baseline,
            "each marker sits on its own item's baseline",
        );
    }

    /// The outside marker hangs in the gutter: the text starts at the
    /// gutter, the marker ends half an em before it, and the measured block
    /// widens by exactly the gutter.
    #[test]
    fn the_outside_marker_hangs_in_the_gutter() {
        let options = opts(DISC);
        let gutter = gutter("One", &options);
        assert!(gutter > 0.0);
        let listed = flow_of("One", DISC, None);
        let bullet = gid_of('\u{2022}');
        assert_eq!(listed.glyphs[0].gid, bullet);
        let text_x = listed.glyphs[1].x;
        assert!((text_x - gutter).abs() < 0.01, "{text_x} vs {gutter}");
        let font = crate::face_of(Face::Regular).expect("parses");
        let cmap = font.cmap().expect("a cmap");
        let marker_end = listed.glyphs[0].x + marker_width(&font, &cmap, "\u{2022}", 16.0);
        let expected_end = gutter - gap(16.0);
        assert!(
            (marker_end - expected_end).abs() < 0.01,
            "{marker_end} vs {expected_end}",
        );
        let (plain_w, _) = line::extent("One", &opts(List::NONE), None);
        let (listed_w, _) = line::extent("One", &options, None);
        assert!(
            (listed_w - plain_w - gutter).abs() < 0.01,
            "{listed_w} vs {plain_w} + {gutter}",
        );
    }

    /// Ordinals count from one, carry their period, and share a
    /// right-aligned column.
    #[test]
    fn numbering_increments_with_a_period() {
        let listed = flow_of("a\nb\nc", DECIMAL, None);
        // Per line: digit, period, then the one text glyph.
        assert_eq!(listed.glyphs.len(), 9);
        for (line_at, digit) in ['1', '2', '3'].into_iter().enumerate() {
            assert_eq!(listed.glyphs[line_at * 3].gid, gid_of(digit));
            assert_eq!(listed.glyphs[line_at * 3 + 1].gid, gid_of('.'));
        }
        // Same single-digit width, so the column's right edge is shared.
        assert!((listed.glyphs[1].x - listed.glyphs[4].x).abs() < 0.01);
    }

    /// An inside marker flows with the first line: the text starts one slot
    /// in, and the marker sits between the box edge and the text.
    #[test]
    fn an_inside_marker_flows_with_the_line() {
        let options = opts(DISC_INSIDE);
        assert_eq!(gutter("One", &options), 0.0, "inside hangs nothing");
        let slot = slot("One", &options);
        assert!(slot > 0.0);
        let listed = flow_of("One", DISC_INSIDE, None);
        let text_x = listed.glyphs[1].x;
        assert!((text_x - slot).abs() < 0.01, "{text_x} vs {slot}");
        assert!(listed.glyphs[0].x >= 0.0, "the marker stays in the box");
    }

    /// A soft-wrapped item hangs: the second line starts at the gutter with
    /// no marker of its own, which is the hanging indent.
    #[test]
    fn a_wrapped_item_hangs_at_the_gutter() {
        let options = opts(DISC);
        let g = gutter("alpha beta gamma delta", &options);
        let wrapped = flow_of("alpha beta gamma delta", DISC, Some(120.0));
        let bullet = gid_of('\u{2022}');
        let bullets = wrapped.glyphs.iter().filter(|g| g.gid == bullet).count();
        assert_eq!(bullets, 1, "one item, one marker, however many lines");
        let lines = line::lines("alpha beta gamma delta", &options, Some(120.0));
        assert!(lines.len() > 1, "the test needs a wrap: {lines:?}");
        // Every text glyph sits at or right of the gutter.
        for glyph in wrapped.glyphs.iter().filter(|g| g.gid != bullet) {
            assert!(glyph.x >= g - 0.01, "{} vs {g}", glyph.x);
        }
    }
}
