//! Bare utilities — the whole class is the keyword.
//!
//! One of the two shapes `0004-tailwind-subset.md` describes; the other is in
//! `stems.rs`. Split so neither file argues with the 800-line cap.

use crate::family::Section;

/// Bare utilities: the whole class is the keyword.
pub const BARE: &[(&str, Section)] = &[
    // Position
    ("static", Section::Position),
    ("relative", Section::Position),
    ("absolute", Section::Position),
    ("fixed", Section::Position),
    ("sticky", Section::Position),
    // Auto layout
    ("flex", Section::AutoLayout),
    ("inline-flex", Section::AutoLayout),
    ("flex-row", Section::AutoLayout),
    ("flex-row-reverse", Section::AutoLayout),
    ("flex-col", Section::AutoLayout),
    ("flex-col-reverse", Section::AutoLayout),
    ("flex-wrap", Section::AutoLayout),
    ("flex-wrap-reverse", Section::AutoLayout),
    ("flex-nowrap", Section::AutoLayout),
    ("flex-1", Section::AutoLayout),
    ("flex-auto", Section::AutoLayout),
    ("flex-initial", Section::AutoLayout),
    ("flex-none", Section::AutoLayout),
    ("grow", Section::AutoLayout),
    ("grow-0", Section::AutoLayout),
    ("shrink", Section::AutoLayout),
    ("shrink-0", Section::AutoLayout),
    // Grid (D-054)
    ("grid", Section::Grid),
    ("inline-grid", Section::Grid),
    // Stroke
    ("border", Section::Stroke),
    ("border-solid", Section::Stroke),
    ("border-dashed", Section::Stroke),
    ("border-dotted", Section::Stroke),
    ("border-none", Section::Stroke),
    ("ring-inset", Section::Stroke),
    // Typography
    ("italic", Section::Typography),
    ("not-italic", Section::Typography),
    ("underline", Section::Typography),
    ("overline", Section::Typography),
    ("line-through", Section::Typography),
    ("no-underline", Section::Typography),
    ("uppercase", Section::Typography),
    ("lowercase", Section::Typography),
    ("capitalize", Section::Typography),
    ("normal-case", Section::Typography),
    ("truncate", Section::Typography),
    ("text-ellipsis", Section::Typography),
    ("text-clip", Section::Typography),
    ("text-left", Section::Typography),
    ("text-center", Section::Typography),
    ("text-right", Section::Typography),
    ("text-justify", Section::Typography),
    ("tabular-nums", Section::Typography),
    ("proportional-nums", Section::Typography),
    ("lining-nums", Section::Typography),
    ("oldstyle-nums", Section::Typography),
    ("slashed-zero", Section::Typography),
    ("ordinal", Section::Typography),
    ("fraction", Section::Typography),
    ("break-words", Section::Typography),
    ("break-all", Section::Typography),
    ("break-keep", Section::Typography),
    ("list-none", Section::Typography),
    ("list-disc", Section::Typography),
    ("list-decimal", Section::Typography),
    ("list-inside", Section::Typography),
    ("list-outside", Section::Typography),
    // Fill
    ("bg-no-repeat", Section::Fill),
    ("bg-repeat", Section::Fill),
    ("bg-cover", Section::Fill),
    ("bg-contain", Section::Fill),
    ("bg-center", Section::Fill),
    ("bg-radial", Section::Fill),
    ("bg-conic", Section::Fill),
    ("object-contain", Section::Fill),
    ("object-cover", Section::Fill),
    ("object-fill", Section::Fill),
    ("object-none", Section::Fill),
    // The fifth object-fit keyword. `conflict.rs` already listed it in the
    // object-fit group; without this entry the parser rejected it anyway.
    ("object-scale-down", Section::Fill),
    // Appearance
    ("hidden", Section::Appearance),
    ("block", Section::Appearance),
    ("inline", Section::Appearance),
    ("inline-block", Section::Appearance),
    ("contents", Section::Appearance),
    ("invisible", Section::Appearance),
    ("visible", Section::Appearance),
    // Transition
    ("transition", Section::Transition),
];
