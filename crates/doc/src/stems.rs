//! Stems — utilities that take a value after a dash.
//!
//! A transcription of `0004-tailwind-subset.md`'s tables, and it should read like
//! one: if a row here is not in the spec, the row is wrong.
//!
//! Matched longest-first by `family::lookup`, so `border-t` beats `border` on
//! `border-t-2`.

use crate::family::{Section, Stem, ValueSpec};
use crate::theme::Namespace;

const ALIGN: &[&str] = &["start", "center", "end", "stretch", "baseline"];
const JUSTIFY: &[&str] = &["start", "center", "end", "between"];
const PLACE: &[&str] = &["start", "center", "end", "stretch"];
const SIZE_WORDS: &[&str] = &["auto", "full", "screen", "min", "max", "fit", "px"];
const INSET_WORDS: &[&str] = &["auto", "full", "px"];
const BLEND: &[&str] = &[
    "normal",
    "multiply",
    "screen",
    "overlay",
    "darken",
    "lighten",
    "color-dodge",
    "color-burn",
    "hard-light",
    "soft-light",
    "difference",
    "exclusion",
    "hue",
    "saturation",
    "color",
    "luminosity",
];
/// `mix-blend-*` only: Tailwind gives the element family `plus-lighter` on
/// top of the 16 CSS blend keywords, and `background-blend-mode` has no such
/// value, so `bg-blend-*` keeps [`BLEND`] alone.
const MIX_BLEND: &[&str] = &[
    "normal",
    "multiply",
    "screen",
    "overlay",
    "darken",
    "lighten",
    "color-dodge",
    "color-burn",
    "hard-light",
    "soft-light",
    "difference",
    "exclusion",
    "hue",
    "saturation",
    "color",
    "luminosity",
    "plus-lighter",
];

/// Stems, each taking a value. Matched longest-first, so `border-t` beats
/// `border` on `border-t-2`.
pub const STEMS: &[Stem] = &[
    // --- Position ---------------------------------------------------------
    stem(
        "top",
        Length(Namespace::Spacing, INSET_WORDS),
        Section::Position,
        true,
    ),
    stem(
        "right",
        Length(Namespace::Spacing, INSET_WORDS),
        Section::Position,
        true,
    ),
    stem(
        "bottom",
        Length(Namespace::Spacing, INSET_WORDS),
        Section::Position,
        true,
    ),
    stem(
        "left",
        Length(Namespace::Spacing, INSET_WORDS),
        Section::Position,
        true,
    ),
    stem(
        "inset-x",
        Length(Namespace::Spacing, INSET_WORDS),
        Section::Position,
        true,
    ),
    stem(
        "inset-y",
        Length(Namespace::Spacing, INSET_WORDS),
        Section::Position,
        true,
    ),
    stem(
        "inset",
        Length(Namespace::Spacing, INSET_WORDS),
        Section::Position,
        true,
    ),
    stem(
        "z",
        ValueSpec::Int {
            max: 50,
            keywords: &["auto"],
        },
        Section::Position,
        false,
    ),
    stem("rotate", ValueSpec::Angle, Section::Position, true),
    stem(
        "scale-x",
        ValueSpec::Int {
            max: 200,
            keywords: &[],
        },
        Section::Position,
        true,
    ),
    stem(
        "scale-y",
        ValueSpec::Int {
            max: 200,
            keywords: &[],
        },
        Section::Position,
        true,
    ),
    // --- Sizing -----------------------------------------------------------
    stem(
        "min-w",
        Length(Namespace::Spacing, SIZE_WORDS),
        Section::Sizing,
        false,
    ),
    stem(
        "min-h",
        Length(Namespace::Spacing, SIZE_WORDS),
        Section::Sizing,
        false,
    ),
    stem(
        "max-w",
        ValueSpec::MaxWidthStem {
            keywords: SIZE_WORDS,
        },
        Section::Sizing,
        false,
    ),
    stem(
        "max-h",
        Length(Namespace::Spacing, SIZE_WORDS),
        Section::Sizing,
        false,
    ),
    stem(
        "basis",
        Length(Namespace::Spacing, SIZE_WORDS),
        Section::Sizing,
        false,
    ),
    stem(
        "aspect",
        Length(Namespace::Aspect, &["square", "video", "auto"]),
        Section::Sizing,
        false,
    ),
    stem(
        "size",
        Length(Namespace::Spacing, SIZE_WORDS),
        Section::Sizing,
        false,
    ),
    stem(
        "w",
        Length(Namespace::Spacing, SIZE_WORDS),
        Section::Sizing,
        false,
    ),
    stem(
        "h",
        Length(Namespace::Spacing, SIZE_WORDS),
        Section::Sizing,
        false,
    ),
    // --- Auto layout ------------------------------------------------------
    stem("items", ValueSpec::Enum(ALIGN), Section::AutoLayout, false),
    stem(
        "justify",
        ValueSpec::Enum(JUSTIFY),
        Section::AutoLayout,
        false,
    ),
    stem(
        "content",
        ValueSpec::Enum(&["start", "center", "end", "between", "stretch"]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "self",
        ValueSpec::Enum(&["auto", "start", "center", "end", "stretch", "baseline"]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "gap-x",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "gap-y",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "gap",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "px",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "py",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "pt",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "pr",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "pb",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "pl",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "ps",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "pe",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "p",
        Length(Namespace::Spacing, &[]),
        Section::AutoLayout,
        false,
    ),
    stem(
        "mx",
        Length(Namespace::Spacing, &["auto"]),
        Section::AutoLayout,
        true,
    ),
    stem(
        "my",
        Length(Namespace::Spacing, &["auto"]),
        Section::AutoLayout,
        true,
    ),
    stem(
        "mt",
        Length(Namespace::Spacing, &["auto"]),
        Section::AutoLayout,
        true,
    ),
    stem(
        "mr",
        Length(Namespace::Spacing, &["auto"]),
        Section::AutoLayout,
        true,
    ),
    stem(
        "mb",
        Length(Namespace::Spacing, &["auto"]),
        Section::AutoLayout,
        true,
    ),
    stem(
        "ml",
        Length(Namespace::Spacing, &["auto"]),
        Section::AutoLayout,
        true,
    ),
    stem(
        "m",
        Length(Namespace::Spacing, &["auto"]),
        Section::AutoLayout,
        true,
    ),
    stem(
        "order",
        ValueSpec::Int {
            max: 12,
            keywords: &["first", "last", "none"],
        },
        Section::AutoLayout,
        true,
    ),
    // --- Grid (D-054) -----------------------------------------------------
    stem(
        "grid-cols",
        ValueSpec::Int {
            max: 12,
            keywords: &["none"],
        },
        Section::Grid,
        false,
    ),
    stem(
        "grid-rows",
        ValueSpec::Int {
            max: 6,
            keywords: &["none"],
        },
        Section::Grid,
        false,
    ),
    stem(
        "col-span",
        ValueSpec::Int {
            max: 12,
            keywords: &["full"],
        },
        Section::Grid,
        false,
    ),
    stem(
        "row-span",
        ValueSpec::Int {
            max: 6,
            keywords: &["full"],
        },
        Section::Grid,
        false,
    ),
    stem(
        "col-start",
        ValueSpec::Int {
            max: 13,
            keywords: &["auto"],
        },
        Section::Grid,
        false,
    ),
    stem(
        "col-end",
        ValueSpec::Int {
            max: 13,
            keywords: &["auto"],
        },
        Section::Grid,
        false,
    ),
    stem(
        "row-start",
        ValueSpec::Int {
            max: 7,
            keywords: &["auto"],
        },
        Section::Grid,
        false,
    ),
    stem(
        "row-end",
        ValueSpec::Int {
            max: 7,
            keywords: &["auto"],
        },
        Section::Grid,
        false,
    ),
    stem(
        "auto-cols",
        ValueSpec::Enum(&["auto", "min", "max", "fr"]),
        Section::Grid,
        false,
    ),
    stem(
        "auto-rows",
        ValueSpec::Enum(&["auto", "min", "max", "fr"]),
        Section::Grid,
        false,
    ),
    stem("place-items", ValueSpec::Enum(PLACE), Section::Grid, false),
    stem(
        "place-content",
        ValueSpec::Enum(PLACE),
        Section::Grid,
        false,
    ),
    stem("place-self", ValueSpec::Enum(PLACE), Section::Grid, false),
    // --- Fill -------------------------------------------------------------
    stem(
        "bg-linear-to",
        ValueSpec::Enum(&["t", "tr", "r", "br", "b", "bl", "l", "tl"]),
        Section::Fill,
        false,
    ),
    // `bg-linear-45` and `-bg-linear-45`: an explicit gradient angle, the
    // Tailwind v4 spelling (`linear-gradient(45deg in oklab, ...)`). Signed
    // because Tailwind's negative form is the leading dash, like `-rotate-*`.
    stem("bg-linear", ValueSpec::Angle, Section::Fill, true),
    // `bg-conic-45` and `-bg-conic-45`: the conic gradient's from-angle
    // (`conic-gradient(from 45deg in oklab, ...)`). The bare `bg-conic`
    // (no angle) lives in `BARE`.
    stem("bg-conic", ValueSpec::Angle, Section::Fill, true),
    stem("bg-blend", ValueSpec::Enum(BLEND), Section::Fill, false),
    stem(
        "bg",
        Color(Namespace::Color, &["transparent", "current"]),
        Section::Fill,
        false,
    ),
    // `from-accent` is a stop colour; `from-10%` is that stop's position
    // (Tailwind v4's `from-<percentage>` form). One stem carries both, the
    // way `text-` carries a size and a colour, and `conflict` splits them so
    // a position never overrides a colour.
    stem(
        "from",
        GradientStop(Namespace::Color, &["transparent", "current"]),
        Section::Fill,
        false,
    ),
    stem(
        "via",
        GradientStop(Namespace::Color, &["transparent", "current"]),
        Section::Fill,
        false,
    ),
    stem(
        "to",
        GradientStop(Namespace::Color, &["transparent", "current"]),
        Section::Fill,
        false,
    ),
    stem(
        "fill",
        Color(Namespace::Color, &["none", "current"]),
        Section::Fill,
        false,
    ),
    stem(
        "stroke",
        Color(Namespace::Color, &["none", "current"]),
        Section::Fill,
        false,
    ),
    stem(
        "object",
        // The nine object-position keywords. The corners are Tailwind v4's
        // spellings (verified against its object-position docs 2026-12-31):
        // vertical first, `object-top-left`, not v3's `object-left-top`.
        ValueSpec::Enum(&[
            "top",
            "right",
            "bottom",
            "left",
            "center",
            "top-left",
            "top-right",
            "bottom-left",
            "bottom-right",
        ]),
        Section::Fill,
        false,
    ),
    // Text lists (0045): the marker style and where it sits. Two conflict
    // groups in `conflict.rs` keep one of each per node.
    stem(
        "list",
        ValueSpec::Enum(&["none", "disc", "decimal", "inside", "outside"]),
        Section::Typography,
        false,
    ),
    // --- Stroke -----------------------------------------------------------
    stem(
        "rounded-tl",
        Length(Namespace::Radius, &["none", "full"]),
        Section::Stroke,
        false,
    ),
    stem(
        "rounded-tr",
        Length(Namespace::Radius, &["none", "full"]),
        Section::Stroke,
        false,
    ),
    stem(
        "rounded-br",
        Length(Namespace::Radius, &["none", "full"]),
        Section::Stroke,
        false,
    ),
    stem(
        "rounded-bl",
        Length(Namespace::Radius, &["none", "full"]),
        Section::Stroke,
        false,
    ),
    stem(
        "rounded-t",
        Length(Namespace::Radius, &["none", "full"]),
        Section::Stroke,
        false,
    ),
    stem(
        "rounded-r",
        Length(Namespace::Radius, &["none", "full"]),
        Section::Stroke,
        false,
    ),
    stem(
        "rounded-b",
        Length(Namespace::Radius, &["none", "full"]),
        Section::Stroke,
        false,
    ),
    stem(
        "rounded-l",
        Length(Namespace::Radius, &["none", "full"]),
        Section::Stroke,
        false,
    ),
    stem(
        "rounded",
        Length(Namespace::Radius, &["none", "full"]),
        Section::Stroke,
        false,
    ),
    stem(
        "border-x",
        Length(Namespace::Spacing, &[]),
        Section::Stroke,
        false,
    ),
    stem(
        "border-y",
        Length(Namespace::Spacing, &[]),
        Section::Stroke,
        false,
    ),
    stem(
        "border-t",
        ValueSpec::Int {
            max: 64,
            keywords: &[],
        },
        Section::Stroke,
        false,
    ),
    stem(
        "border-r",
        ValueSpec::Int {
            max: 64,
            keywords: &[],
        },
        Section::Stroke,
        false,
    ),
    stem(
        "border-b",
        ValueSpec::Int {
            max: 64,
            keywords: &[],
        },
        Section::Stroke,
        false,
    ),
    stem(
        "border-l",
        ValueSpec::Int {
            max: 64,
            keywords: &[],
        },
        Section::Stroke,
        false,
    ),
    stem(
        "border",
        ValueSpec::BorderStem {
            keywords: &["transparent", "current"],
        },
        Section::Stroke,
        false,
    ),
    stem(
        "outline-offset",
        Length(Namespace::Spacing, &[]),
        Section::Stroke,
        false,
    ),
    stem(
        "outline",
        Color(Namespace::Color, &["none", "hidden", "current"]),
        Section::Stroke,
        false,
    ),
    stem(
        "ring-offset",
        Length(Namespace::Spacing, &[]),
        Section::Stroke,
        false,
    ),
    stem(
        "ring",
        Color(Namespace::Color, &["transparent", "current"]),
        Section::Stroke,
        false,
    ),
    // --- Effects ----------------------------------------------------------
    stem(
        "inset-shadow",
        Length(Namespace::InsetShadow, &["none"]),
        Section::Effects,
        false,
    ),
    stem(
        "drop-shadow",
        Length(Namespace::DropShadow, &["none"]),
        Section::Effects,
        false,
    ),
    stem(
        "backdrop-blur",
        Length(Namespace::Blur, &["none"]),
        Section::Effects,
        false,
    ),
    stem(
        "shadow",
        Length(Namespace::Shadow, &["none"]),
        Section::Effects,
        false,
    ),
    stem(
        "blur",
        Length(Namespace::Blur, &["none"]),
        Section::Effects,
        false,
    ),
    stem(
        "opacity",
        ValueSpec::Int {
            max: 100,
            keywords: &[],
        },
        Section::Effects,
        false,
    ),
    stem(
        "mix-blend",
        ValueSpec::Enum(MIX_BLEND),
        Section::Effects,
        false,
    ),
    // --- Typography -------------------------------------------------------
    stem(
        "leading",
        Length(Namespace::Leading, &["none"]),
        Section::Typography,
        false,
    ),
    stem(
        "tracking",
        Length(Namespace::Tracking, &[]),
        Section::Typography,
        true,
    ),
    stem(
        "line-clamp",
        ValueSpec::Int {
            max: 6,
            keywords: &["none"],
        },
        Section::Typography,
        false,
    ),
    stem(
        "indent",
        Length(Namespace::Spacing, &[]),
        Section::Typography,
        false,
    ),
    stem(
        "whitespace",
        ValueSpec::Enum(&["normal", "nowrap", "pre", "pre-line", "pre-wrap"]),
        Section::Typography,
        false,
    ),
    stem(
        "align",
        ValueSpec::Enum(&["top", "middle", "bottom", "baseline"]),
        Section::Typography,
        false,
    ),
    stem(
        "decoration",
        Color(Namespace::Color, &["solid", "dashed", "dotted", "current"]),
        Section::Typography,
        false,
    ),
    stem("font", ValueSpec::FontStem, Section::Typography, false),
    stem("text", ValueSpec::TextStem, Section::Typography, false),
    // --- Overflow ---------------------------------------------------------
    stem(
        "overflow-x",
        ValueSpec::Enum(&["auto", "hidden", "clip", "visible", "scroll"]),
        Section::Overflow,
        false,
    ),
    stem(
        "overflow-y",
        ValueSpec::Enum(&["auto", "hidden", "clip", "visible", "scroll"]),
        Section::Overflow,
        false,
    ),
    stem(
        "overflow",
        ValueSpec::Enum(&["auto", "hidden", "clip", "visible", "scroll"]),
        Section::Overflow,
        false,
    ),
    // --- Transition -------------------------------------------------------
    stem(
        "transition",
        ValueSpec::Enum(&["colors", "opacity", "shadow", "transform", "all", "none"]),
        Section::Transition,
        false,
    ),
    stem("duration", ValueSpec::Duration, Section::Transition, false),
    stem("delay", ValueSpec::Duration, Section::Transition, false),
    stem(
        "ease",
        Length(Namespace::Ease, &["linear", "in", "out", "in-out"]),
        Section::Transition,
        false,
    ),
];

// Shorthands that keep the table above readable at a glance.
#[allow(non_snake_case)]
const fn Length(ns: Namespace, keywords: &'static [&'static str]) -> ValueSpec {
    ValueSpec::Length { ns, keywords }
}
#[allow(non_snake_case)]
const fn Color(ns: Namespace, keywords: &'static [&'static str]) -> ValueSpec {
    ValueSpec::Color { ns, keywords }
}
#[allow(non_snake_case)]
const fn GradientStop(ns: Namespace, keywords: &'static [&'static str]) -> ValueSpec {
    ValueSpec::GradientStop { ns, keywords }
}
const fn stem(name: &'static str, value: ValueSpec, section: Section, signed: bool) -> Stem {
    Stem {
        name,
        value,
        section,
        signed,
    }
}
