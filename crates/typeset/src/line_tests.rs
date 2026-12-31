//! The line module's claims, checked in arithmetic: no GPU, no document.

use crate::line::*;
use crate::{Face, measure};

fn opts(size: f32) -> Options {
    Options::new(Face::Regular, size)
}

fn width_of(text: &str) -> f32 {
    measure(text, Face::Regular, 16.0)
        .expect("the face parses")
        .width
}

#[test]
fn an_unwrapped_run_is_one_line() {
    let laid = lines("Order summary", &opts(16.0), None);
    assert_eq!(laid.len(), 1);
    assert_eq!(
        &"Order summary"[laid[0].start..laid[0].end],
        "Order summary"
    );
    assert!((laid[0].width - width_of("Order summary")).abs() < 0.01);
}

#[test]
fn a_typed_newline_breaks_in_every_mode() {
    let text = "Order\nsummary";
    for wrap in [None, Some(500.0)] {
        let laid = lines(text, &opts(16.0), wrap);
        assert_eq!(laid.len(), 2, "wrap={wrap:?}");
        assert_eq!(&text[laid[0].start..laid[0].end], "Order");
        assert_eq!(&text[laid[1].start..laid[1].end], "summary");
    }
}

#[test]
fn wrapping_breaks_at_a_word_boundary_and_swallows_the_space() {
    let text = "The quick brown fox";
    // Wide enough for "The quick" and not for "The quick brown".
    let budget = width_of("The quick brown") - 1.0;
    let laid = lines(text, &opts(16.0), Some(budget));
    assert!(laid.len() >= 2, "{laid:?}");
    assert_eq!(&text[laid[0].start..laid[0].end], "The quick");
    assert_eq!(&text[laid[1].start..laid[1].end], "brown fox");
    // The swallowed space is not part of either line's width.
    assert!((laid[0].width - width_of("The quick")).abs() < 0.01);
}

#[test]
fn a_word_wider_than_the_box_overflows_alone() {
    let text = "a Incomprehensibilities b";
    let laid = lines(text, &opts(16.0), Some(width_of("a") + 2.0));
    let slices: Vec<&str> = laid.iter().map(|l| &text[l.start..l.end]).collect();
    assert_eq!(slices, ["a", "Incomprehensibilities", "b"]);
}

#[test]
fn two_typed_spaces_are_two_spaces_wide() {
    let one = lines("a b", &opts(16.0), None)[0].width;
    let two = lines("a  b", &opts(16.0), None)[0].width;
    let space = width_of(" ");
    assert!((two - one - space).abs() < 0.01, "{two} vs {one} + {space}");
}

#[test]
fn tracking_widens_a_run_by_one_step_per_glyph() {
    let mut tracked = opts(16.0);
    tracked.tracking = 2.0;
    let plain = lines("Checkout", &opts(16.0), None)[0].width;
    let wide = lines("Checkout", &tracked, None)[0].width;
    // CSS letter-spacing applies after the last glyph too.
    assert!(
        (wide - plain - 2.0 * 8.0).abs() < 0.01,
        "{wide} vs {plain} + 16"
    );
}

#[test]
fn tracking_changes_where_lines_wrap() {
    let text = "The quick brown fox";
    let budget = width_of("The quick") + 4.0;
    let plain = lines(text, &opts(16.0), Some(budget)).len();
    let mut tracked = opts(16.0);
    tracked.tracking = 3.0;
    let wide = lines(text, &tracked, Some(budget)).len();
    assert!(
        wide > plain,
        "tracking must consume wrap budget: {wide} vs {plain}"
    );
}

#[test]
fn the_extent_is_lines_times_leading() {
    let mut options = opts(16.0);
    options.leading = Some(24.0);
    let (w, h) = extent("Order\nsummary", &options, None);
    assert!((h - 48.0).abs() < 0.01, "two 24px lines: {h}");
    assert!((w - width_of("summary").max(width_of("Order"))).abs() < 0.01);
}

#[test]
fn natural_leading_matches_the_single_line_measure() {
    let (_, h) = extent("Order", &opts(16.0), None);
    let single = measure("Order", Face::Regular, 16.0).expect("parses");
    assert!((h - single.height).abs() < 0.01, "{h} vs {}", single.height);
}

#[test]
fn empty_text_still_occupies_one_line() {
    let (_, h) = extent("", &opts(16.0), None);
    assert!(h > 0.0, "an empty text layer keeps a height: {h}");
    assert_eq!(lines("", &opts(16.0), Some(100.0)).len(), 1);
}

#[test]
fn clamp_cuts_the_tail_and_marks_the_ellipsis() {
    let mut options = opts(16.0);
    options.clamp = Some(2);
    let text = "one two three four five six seven eight nine ten";
    let budget = width_of("one two") + 2.0;
    let laid = lines(text, &options, Some(budget));
    assert_eq!(laid.len(), 2);
    assert!(laid[1].ellipsis, "the last kept line carries the ellipsis");
    let (_, h) = extent(text, &options, Some(budget));
    assert!(
        (h - 2.0 * options.leading_px()).abs() < 0.01,
        "the measure honours the clamp: {h}",
    );
}

#[test]
fn the_baseline_sits_half_the_extra_leading_down() {
    let mut options = opts(16.0);
    options.leading = Some(32.0);
    let flowed = flow(
        "Hi",
        &options,
        None,
        200.0,
        32.0,
        Align::Left,
        VAlign::Top,
        Decorations::default(),
    );
    let natural = measure("", Face::Regular, 16.0).expect("parses");
    let expected = (32.0 - natural.height) / 2.0 + natural.baseline;
    assert!(
        (flowed.glyphs[0].baseline - expected).abs() < 0.01,
        "{} vs {expected}",
        flowed.glyphs[0].baseline,
    );
}

#[test]
fn alignment_places_the_pen_and_justify_stretches_the_gaps() {
    let text = "aa bb cc dd";
    let box_w = width_of("aa bb cc") + 2.0;
    let left = flow(
        text,
        &opts(16.0),
        Some(box_w),
        box_w,
        100.0,
        Align::Left,
        VAlign::Top,
        Decorations::default(),
    );
    let right = flow(
        text,
        &opts(16.0),
        Some(box_w),
        box_w,
        100.0,
        Align::Right,
        VAlign::Top,
        Decorations::default(),
    );
    assert!(right.glyphs[0].x > left.glyphs[0].x, "right shifts the pen");

    let justified = flow(
        text,
        &opts(16.0),
        Some(box_w),
        box_w,
        100.0,
        Align::Justify,
        VAlign::Top,
        Decorations::default(),
    );
    // The first line is soft-wrapped, so its last glyph reaches the box edge.
    let first_baseline = justified.glyphs[0].baseline;
    let last_on_first = justified
        .glyphs
        .iter()
        .filter(|g| g.baseline == first_baseline)
        .map(|g| g.x)
        .fold(0.0f32, f32::max);
    let plain_last = left
        .glyphs
        .iter()
        .filter(|g| g.baseline == first_baseline)
        .map(|g| g.x)
        .fold(0.0f32, f32::max);
    assert!(
        last_on_first > plain_last + 0.5,
        "justify stretched: {last_on_first} vs {plain_last}",
    );
    // And the paragraph's last line is never justified.
    let last_baseline = justified.glyphs.last().expect("glyphs").baseline;
    assert!(last_baseline > first_baseline, "two lines");
    let dd_justified = justified
        .glyphs
        .iter()
        .filter(|g| g.baseline == last_baseline)
        .count();
    assert_eq!(dd_justified, 2, "dd alone on the last line");
}

#[test]
fn vertical_alignment_moves_the_stack() {
    let args = ("Hi", opts(16.0), 200.0f32, 100.0f32);
    let at = |valign| {
        flow(
            args.0,
            &args.1,
            None,
            args.2,
            args.3,
            Align::Left,
            valign,
            Decorations::default(),
        )
        .glyphs[0]
            .baseline
    };
    let top = at(VAlign::Top);
    let middle = at(VAlign::Middle);
    let bottom = at(VAlign::Bottom);
    assert!(top < middle && middle < bottom, "{top} {middle} {bottom}");
    let (_, h) = extent("Hi", &opts(16.0), None);
    assert!(((bottom - top) - (100.0 - h)).abs() < 0.01);
    assert!(((middle - top) - (100.0 - h) / 2.0).abs() < 0.01);
}

#[test]
fn truncate_hangs_an_ellipsis_inside_the_box() {
    let mut options = opts(16.0);
    options.clamp = Some(1);
    let text = "a label much too long for its box";
    let box_w = width_of("a label") + 4.0;
    let flowed = flow(
        text,
        &options,
        None,
        box_w,
        20.0,
        Align::Left,
        VAlign::Top,
        Decorations::default(),
    );
    let ellipsis = crate::face_of(Face::Regular)
        .and_then(|f| f.cmap().ok().and_then(|c| c.map_codepoint('…' as u32)))
        .expect("Inter has an ellipsis")
        .0;
    let last = flowed.glyphs.last().expect("glyphs");
    assert_eq!(last.gid, ellipsis, "the ellipsis lands last");
    assert!(last.x < box_w, "and inside the box: {} vs {box_w}", last.x);
    // A short label is left alone.
    let fits = flow(
        "ok",
        &options,
        None,
        box_w,
        20.0,
        Align::Left,
        VAlign::Top,
        Decorations::default(),
    );
    assert!(fits.glyphs.iter().all(|g| g.gid != ellipsis));
}

#[test]
fn indent_moves_the_first_line_of_each_paragraph() {
    let mut options = opts(16.0);
    options.indent = 24.0;
    let text = "first paragraph line\nsecond";
    let budget = width_of("first paragraph") + 26.0;
    let laid = lines(text, &options, Some(budget));
    assert!(laid.len() >= 3, "{laid:?}");
    assert!((laid[0].indent - 24.0).abs() < 0.01, "first line indents");
    assert!(
        (laid[1].indent).abs() < 0.01,
        "a soft-wrapped line does not"
    );
    assert!(
        (laid.last().expect("lines").indent - 24.0).abs() < 0.01,
        "the next paragraph's first line indents again",
    );
    let flowed = flow(
        text,
        &options,
        Some(budget),
        budget,
        100.0,
        Align::Left,
        VAlign::Top,
        Decorations::default(),
    );
    assert!((flowed.glyphs[0].x - 24.0).abs() < 0.01);
}

#[test]
fn decorations_underline_the_line_and_strike_through_it() {
    let flowed = flow(
        "Checkout",
        &opts(16.0),
        None,
        200.0,
        20.0,
        Align::Left,
        VAlign::Top,
        Decorations {
            underline: true,
            overline: false,
            strike: true,
        },
    );
    assert_eq!(flowed.rules.len(), 2);
    let baseline = flowed.glyphs[0].baseline;
    let underline = flowed.rules[0];
    let strike = flowed.rules[1];
    assert!(
        underline.y > baseline,
        "the underline sits below the baseline"
    );
    assert!(strike.y < baseline, "the strike sits above it");
    assert!(strike.y > baseline - 16.0, "and inside the glyph band");
    let width = width_of("Checkout");
    assert!(
        (underline.w - width).abs() < 0.6,
        "{} vs {width}",
        underline.w
    );
    assert!(underline.h >= 1.0);
}

#[test]
fn tabular_figures_land_every_digit_on_one_advance() {
    let figures = Figures {
        tabular: true,
        ..Figures::default()
    };
    let Some(map) = digit_map(Face::Regular, 14.0, figures) else {
        panic!("Inter carries tnum; the shaper must build a digit map");
    };
    let advances: Vec<f32> = ('0'..='9')
        .map(|ch| map.get(ch).expect("a digit").1)
        .collect();
    assert!(
        advances.iter().all(|a| (a - advances[0]).abs() < 0.01),
        "tabular digits share an advance: {advances:?}",
    );
    // And it really substituted: proportional Inter draws a narrower 1.
    let plain = measure("1111", Face::Regular, 14.0).expect("parses").width;
    let tabular = 4.0 * advances[1];
    assert!(
        (tabular - plain).abs() > 0.5,
        "tnum changed the figure: {tabular} vs {plain}",
    );
}

#[test]
fn no_figures_means_no_shaper() {
    assert!(digit_map(Face::Regular, 14.0, Figures::default()).is_none());
}
