//! The property the inspector rests on: write a layout, read it back, get it.
//!
//! Without this, the panel can show one number while the file carries another —
//! and that is not hypothetical. It is exactly the defect PR #26 removed from
//! D-16's layer rail, where a fixture and an inspector disagreed about which
//! node was selected and nothing could notice.
//!
//! `proptest` forks and writes a persistence file, so it cannot build for
//! wasm32. The example-based half of this lives in `layout.rs` and does run on
//! every target.

#![cfg(not(target_arch = "wasm32"))]

use doc::class::parse;
use doc::layout::{Align, Axis, Justify, Layout, Sizing, Wrap};
use doc::theme::Theme;
use proptest::prelude::*;

fn theme() -> Theme {
    Theme::parse(
        r"
@theme {
  --spacing-0: 0px;
  --spacing-1: 4px;
  --spacing-2: 8px;
  --spacing-3: 12px;
  --spacing-4: 16px;
  --spacing-6: 24px;
  --spacing-8: 32px;
}
",
    )
}

/// Lengths a designer can actually type: whole and half pixels. Arbitrary
/// floats would test `f32` formatting rather than the layout model, and would
/// fail on values no inspector can produce.
fn px() -> impl Strategy<Value = f32> {
    (0u32..200).prop_map(|n| n as f32 / 2.0)
}

fn axis() -> impl Strategy<Value = Axis> {
    prop_oneof![
        Just(Axis::Row),
        Just(Axis::RowReverse),
        Just(Axis::Column),
        Just(Axis::ColumnReverse),
    ]
}

fn sizing() -> impl Strategy<Value = Sizing> {
    prop_oneof![
        Just(Sizing::Hug),
        Just(Sizing::Fill),
        px().prop_map(Sizing::Fixed),
    ]
}

fn layout() -> impl Strategy<Value = Layout> {
    (
        axis(),
        prop_oneof![Just(Wrap::None), Just(Wrap::Wrap), Just(Wrap::Reverse)],
        (px(), px()),
        (px(), px(), px(), px()),
        prop_oneof![
            Just(Align::Start),
            Just(Align::Center),
            Just(Align::End),
            Just(Align::Stretch),
            Just(Align::Baseline),
        ],
        prop_oneof![
            Just(Justify::Start),
            Just(Justify::Center),
            Just(Justify::End),
            Just(Justify::Between),
        ],
        sizing(),
        sizing(),
    )
        .prop_map(
            |(axis, wrap, gap, pad, align, justify, width, height)| Layout {
                flex: true,
                axis,
                wrap,
                gap,
                padding: [pad.0, pad.1, pad.2, pad.3],
                align,
                justify,
                width,
                height,
                // The positioning and child-override fields round-trip
                // through their own unit tests; `utilities()` does not
                // serialise them yet, so the property stays about the flex
                // core it has always covered.
                ..Layout::default()
            },
        )
}

proptest! {
    /// Serialise → parse → read is the identity.
    #[test]
    fn a_layout_survives_the_class_string(layout in layout(), parent in axis()) {
        let theme = theme();
        let text = layout.utilities(parent, &theme).join(" ");
        let (list, report) = parse(&text, &theme);
        prop_assert!(
            report.rejects().is_empty(),
            "the write path must only emit classes in the subset: {text} -> {:?}",
            report.rejects()
        );

        let back = Layout::read(&list, parent, &theme);
        prop_assert_eq!(back.flex, layout.flex, "{}", text);
        prop_assert_eq!(back.axis, layout.axis, "{}", text);
        prop_assert_eq!(back.wrap, layout.wrap, "{}", text);
        prop_assert_eq!(back.gap, layout.gap, "{}", text);
        prop_assert_eq!(back.padding, layout.padding, "{}", text);
        prop_assert_eq!(back.align, layout.align, "{}", text);
        prop_assert_eq!(back.justify, layout.justify, "{}", text);
        // Sizing round-trips only because `read` knows the parent axis. It did
        // not when this file was first written, and `serialising_is_stable`
        // is what found it.
        prop_assert_eq!(back.width, layout.width, "{}", text);
        prop_assert_eq!(back.height, layout.height, "{}", text);
    }

    /// Writing a layout twice gives the same string — the canonical form is a
    /// fixed point. A file that re-serialised differently every save would make
    /// every commit a diff of noise.
    #[test]
    fn serialising_is_stable(layout in layout(), parent in axis()) {
        let theme = theme();
        let once = layout.utilities(parent, &theme).join(" ");
        let (list, _) = parse(&once, &theme);
        let twice = Layout::read(&list, parent, &theme).utilities(parent, &theme).join(" ");
        prop_assert_eq!(once, twice);
    }
}
