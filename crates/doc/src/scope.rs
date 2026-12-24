//! What we refuse, and why.
//!
//! Two lists that exist so an error can be specific. A class nobody can place is
//! unhelpful; a class refused by a named decision is actionable.

/// Tailwind's own v3 → v4 renames. Mechanical and lossless, which is why D-055
/// permits this one normalisation and no other: applying it is reading the file
/// correctly rather than changing it.
pub const V3_RENAMES: &[(&str, &str)] = &[
    ("bg-gradient-to-t", "bg-linear-to-t"),
    ("bg-gradient-to-tr", "bg-linear-to-tr"),
    ("bg-gradient-to-r", "bg-linear-to-r"),
    ("bg-gradient-to-br", "bg-linear-to-br"),
    ("bg-gradient-to-b", "bg-linear-to-b"),
    ("bg-gradient-to-bl", "bg-linear-to-bl"),
    ("bg-gradient-to-l", "bg-linear-to-l"),
    ("bg-gradient-to-tl", "bg-linear-to-tl"),
    ("shadow-sm", "shadow-xs"),
    ("rounded-sm", "rounded-xs"),
    ("flex-shrink", "shrink"),
    ("flex-shrink-0", "shrink-0"),
    ("flex-grow", "grow"),
    ("flex-grow-0", "grow-0"),
    ("overflow-ellipsis", "text-ellipsis"),
    ("outline-none", "outline-hidden"),
];

/// Utilities that are real Tailwind, understood, and deliberately out of v1.
///
/// Separate from "unknown" so an import report can count them (D-055) and a v2
/// revisit can measure real usage instead of guessing.
pub const OUT_OF_SCOPE: &[(&str, &str, &str)] = &[
    (
        "space-x",
        "D-053",
        "a `> * + *` child rule, so a selector; `gap` is the control",
    ),
    (
        "space-y",
        "D-053",
        "a `> * + *` child rule, so a selector; `gap` is the control",
    ),
    (
        "divide-x",
        "D-053",
        "a child-combinator rule, same as space-*",
    ),
    (
        "divide-y",
        "D-053",
        "a child-combinator rule, same as space-*",
    ),
    (
        "animate",
        "D-053",
        "a keyframe animation needs an @keyframes grammar and no control authors one",
    ),
    (
        "translate-x",
        "D-053",
        "no Figma control, and it makes the render disagree with the W/H fields",
    ),
    (
        "translate-y",
        "D-053",
        "no Figma control, and it makes the render disagree with the W/H fields",
    ),
    ("skew-x", "D-053", "no inspector control"),
    ("skew-y", "D-053", "no inspector control"),
    ("cursor", "D-053", "no inspector control"),
    ("pointer-events", "D-053", "no inspector control"),
    ("select", "D-053", "no inspector control"),
    (
        "grid-flow",
        "D-054",
        "dense packing makes visual order diverge from source order",
    ),
    (
        "container",
        "D-053",
        "no inspector control; use max-w-* with a --container-* token",
    ),
];
