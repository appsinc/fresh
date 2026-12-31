//! Auto Layout, read from and written back to the class string.
//!
//! `0034-auto-layout.md` is normative. The decision this file embodies is that
//! **there is no parallel layout model**: a frame's layout *is* its `className`,
//! read on demand and written back as a class edit. A `prop:gap` beside `class`
//! would be two writable sources for one fact, and the CRDT would let a
//! collaborator set either without the other — a disagreement with no merge rule
//! that can repair it, because neither value is wrong.
//!
//! This module is a **pure value layer**. It does not solve layout; `crates/client`
//! does that over `rune-layout`. Keeping the two apart is what lets the solve be
//! tested against known flexbox results without a document, and this be tested
//! against known class strings without an engine.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::class::{Class, ClassList, parse};
use crate::conflict::merge_with;
use crate::theme::{Namespace, Theme};

pub use crate::grid::{GridTracks, Place, Span, auto_fit_min};

/// Main-axis direction. `flex-row` is CSS's default and therefore ours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Axis {
    #[default]
    Row,
    RowReverse,
    Column,
    ColumnReverse,
}

impl Axis {
    /// The utility that spells this direction.
    ///
    /// `Row` spells itself explicitly rather than relying on the default: a
    /// frame that said `flex-col` and is being set back to a row needs a class
    /// that *replaces* it, and "no class" cannot replace anything.
    #[must_use]
    pub const fn utility(self) -> &'static str {
        match self {
            Self::Row => "flex-row",
            Self::RowReverse => "flex-row-reverse",
            Self::Column => "flex-col",
            Self::ColumnReverse => "flex-col-reverse",
        }
    }

    /// Whether the main axis runs horizontally. Decides what `Fill` means.
    #[must_use]
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Row | Self::RowReverse)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Wrap {
    #[default]
    None,
    Wrap,
    Reverse,
}

impl Wrap {
    #[must_use]
    pub const fn utility(self) -> &'static str {
        match self {
            Self::None => "flex-nowrap",
            Self::Wrap => "flex-wrap",
            Self::Reverse => "flex-wrap-reverse",
        }
    }
}

/// One edge of the padding box, with the stem that writes it.
///
/// CSS order, matching [`Layout::padding`]'s indices, so `side as usize`
/// reads the matching value out of the array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    #[must_use]
    pub const fn stem(self) -> &'static str {
        match self {
            Self::Top => "pt",
            Self::Right => "pr",
            Self::Bottom => "pb",
            Self::Left => "pl",
        }
    }
}

/// Cross-axis alignment — `items-*`. CSS's default is `stretch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    Start,
    Center,
    End,
    #[default]
    Stretch,
    Baseline,
}

impl Align {
    #[must_use]
    pub const fn utility(self) -> &'static str {
        match self {
            Self::Start => "items-start",
            Self::Center => "items-center",
            Self::End => "items-end",
            Self::Stretch => "items-stretch",
            Self::Baseline => "items-baseline",
        }
    }
}

/// Main-axis distribution — `justify-*`. `between` is Figma's "space between".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    Between,
}

impl Justify {
    #[must_use]
    pub const fn utility(self) -> &'static str {
        match self {
            Self::Start => "justify-start",
            Self::Center => "justify-center",
            Self::End => "justify-end",
            Self::Between => "justify-between",
        }
    }
}

/// Figma's three sizing modes, which is what the inspector shows.
///
/// `Fill` is the one that is not local: whether it spells `flex-1` or `w-full`
/// depends on the **parent's** axis. That is CSS's doing rather than ours, and
/// [`Layout::fill_utility`] is where it is resolved.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Sizing {
    #[default]
    Hug,
    Fill,
    Fixed(f32),
}

/// Which axis a sizing applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dim {
    Width,
    Height,
}

impl Dim {
    const fn stem(self) -> &'static str {
        match self {
            Self::Width => "w",
            Self::Height => "h",
        }
    }
}

/// A frame's layout, with every length resolved to pixels.
///
/// Defaults are **CSS's, not Figma's** — a frame carrying `flex` and nothing
/// else is a row, no wrap, no gap, no padding, `items-stretch`, `justify-start`,
/// hugging both axes. Inventing friendlier defaults here would make the canvas
/// disagree with the browser, which is the one failure the exact render path
/// exists to prevent.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    /// Whether the frame is a flex container at all. A frame without it still
    /// has children; they lay out as a block.
    pub flex: bool,
    pub axis: Axis,
    pub wrap: Wrap,
    /// `(x, y)` — column gap and row gap, in pixels.
    pub gap: (f32, f32),
    /// `[top, right, bottom, left]`, in pixels. CSS order.
    pub padding: [f32; 4],
    pub align: Align,
    pub justify: Justify,
    pub width: Sizing,
    pub height: Sizing,
    /// `absolute`: the node leaves flow and its insets place it.
    pub absolute: bool,
    /// `[top, right, bottom, left]` insets in pixels; `None` is auto. Only
    /// read when `absolute` is set, but parsed regardless so toggling
    /// absolute off and on does not forget where the node sat.
    pub inset: [Option<f32>; 4],
    /// Minimum and maximum sizes, when stated.
    pub min_width: Option<f32>,
    pub min_height: Option<f32>,
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
    /// `self-*`: this child's own cross-axis override, `None` for auto.
    pub align_self: Option<Align>,
    /// `grow` / `grow-0`, only when stated explicitly. `flex-1` keeps its
    /// own meaning through [`Sizing::Fill`].
    pub grow: Option<bool>,
    /// `order-*`, when stated. `first` is `-9999`, `last` is `9999`, the
    /// values Tailwind itself compiles to.
    pub order: Option<i32>,
    /// `grid` / `inline-grid`: the frame is a grid container (D-054). When
    /// both `flex` and `grid` are written by hand, grid wins — the write
    /// path can never produce the pair, because the two share the display
    /// conflict group.
    pub grid: bool,
    /// `grid-cols-*`: the explicit column tracks, `None` for auto columns.
    pub grid_cols: Option<GridTracks>,
    /// `grid-rows-*`. Rows never carry the auto-fit form: the subset admits
    /// that template on columns only.
    pub grid_rows: Option<GridTracks>,
    /// `col-span-*` / `row-span-*`: this child's own span, `None` for auto.
    pub col_span: Option<Span>,
    pub row_span: Option<Span>,
    /// `col-start-*` and kin: 1-based explicit lines, `None` for auto.
    pub col_start: Option<i16>,
    pub col_end: Option<i16>,
    pub row_start: Option<i16>,
    pub row_end: Option<i16>,
    /// `place-items-*` / `place-content-*`: the container's two-axis
    /// alignment shorthands. `place-self-*` is the child's own.
    pub place_items: Option<Place>,
    pub place_content: Option<Place>,
    pub place_self: Option<Place>,
}

impl Layout {
    /// Read a frame's layout out of its classes.
    ///
    /// `parent` is the containing frame's axis, for the same reason
    /// [`Layout::utilities`] needs it: `flex-1` grows along the **parent's**
    /// main axis, so which of `width` and `height` it sets is not knowable from
    /// the class alone. Reading and writing take the same argument because they
    /// are the same question asked in two directions.
    ///
    /// A frame whose parent is the canvas root is given [`Axis::Row`], CSS's own
    /// default for a block context.
    ///
    /// Inert classes carry no layout: we do not know what they set, so they are
    /// passed over in silence rather than guessed at (D-055).
    #[must_use]
    pub fn read(classes: &ClassList, parent: Axis, theme: &Theme) -> Self {
        let mut out = Self::default();
        for class in classes.accepted() {
            // A variant-carrying class describes a *state*, not the base layout.
            // `md:flex-col` is a different breakpoint's answer, and folding it
            // into the base would show the designer a layout no viewport has.
            if !class.variants.is_empty() {
                continue;
            }
            out.absorb(&class.utility, parent, theme);
        }
        out
    }

    fn absorb(&mut self, utility: &str, parent: Axis, theme: &Theme) {
        match utility {
            "flex" | "inline-flex" => self.flex = true,
            "grid" | "inline-grid" => self.grid = true,
            "flex-row" => self.axis = Axis::Row,
            "flex-row-reverse" => self.axis = Axis::RowReverse,
            "flex-col" => self.axis = Axis::Column,
            "flex-col-reverse" => self.axis = Axis::ColumnReverse,
            "flex-wrap" => self.wrap = Wrap::Wrap,
            "flex-wrap-reverse" => self.wrap = Wrap::Reverse,
            "flex-nowrap" => self.wrap = Wrap::None,
            "absolute" => self.absolute = true,
            "static" | "relative" => self.absolute = false,
            "grow-0" => self.grow = Some(false),
            "self-auto" => self.align_self = None,
            "order-first" => self.order = Some(-9999),
            "order-last" => self.order = Some(9999),
            "order-none" => self.order = Some(0),
            "flex-1" | "grow" => {
                if utility == "grow" {
                    self.grow = Some(true);
                }
                // Along the parent's main axis only. Setting both was a real bug
                // caught by `serialising_is_stable`: canonical order puts `h-0`
                // (Sizing) before `flex-1` (AutoLayout), so a frame that was
                // zero-height and growing read back as growing in both axes.
                if parent.is_horizontal() {
                    self.width = Sizing::Fill;
                } else {
                    self.height = Sizing::Fill;
                }
            }
            _ => self.absorb_valued(utility, theme),
        }
    }

    /// Stems that take a value, **longest first**.
    ///
    /// Longest-first is not a tidiness choice: `gap-x-4` and `gap-4` both begin
    /// `gap-`, so splitting at the first dash reads the x-axis gap as the value
    /// `x-4` and silently sets nothing. `stems.rs` matches the same way, and the
    /// two must agree or a class the parser accepted would carry no layout.
    const VALUED: &'static [&'static str] = &[
        "place-content",
        "place-items",
        "place-self",
        "grid-cols",
        "grid-rows",
        "col-start",
        "col-span",
        "col-end",
        "row-start",
        "row-span",
        "row-end",
        "inset-x",
        "inset-y",
        "inset",
        "gap-x",
        "gap-y",
        "items",
        "justify",
        "bottom",
        "right",
        "order",
        "min-w",
        "min-h",
        "max-w",
        "max-h",
        "left",
        "self",
        "gap",
        "top",
        "px",
        "py",
        "pt",
        "pr",
        "pb",
        "pl",
        "p",
        "w",
        "h",
    ];

    fn absorb_valued(&mut self, utility: &str, theme: &Theme) {
        // A leading dash negates the value: `-top-4` is a negative inset,
        // the one place the subset admits signed lengths besides margins.
        let (negated, utility) = match utility.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, utility),
        };
        let Some((stem, value)) = Self::VALUED.iter().find_map(|stem| {
            utility
                .strip_prefix(stem)
                .and_then(|rest| rest.strip_prefix('-').map(|value| (*stem, value)))
        }) else {
            return;
        };
        let signed = |px: f32| if negated { -px } else { px };
        if crate::grid::absorb(self, stem, value) {
            return;
        }
        match stem {
            "top" | "right" | "bottom" | "left" | "inset" | "inset-x" | "inset-y" => {
                let px = if value == "auto" {
                    None
                } else {
                    length(value, theme).map(signed)
                };
                match stem {
                    "top" => self.inset[0] = px,
                    "right" => self.inset[1] = px,
                    "bottom" => self.inset[2] = px,
                    "left" => self.inset[3] = px,
                    "inset-x" => {
                        self.inset[1] = px;
                        self.inset[3] = px;
                    }
                    "inset-y" => {
                        self.inset[0] = px;
                        self.inset[2] = px;
                    }
                    _ => self.inset = [px; 4],
                }
            }
            "min-w" | "min-h" | "max-w" | "max-h" => {
                let px = length(value, theme);
                match stem {
                    "min-w" => self.min_width = px,
                    "min-h" => self.min_height = px,
                    "max-w" => self.max_width = px,
                    _ => self.max_height = px,
                }
            }
            "self" => self.align_self = align_from(value),
            "order" => self.order = value.parse::<i32>().ok().map(|n| signed(n as f32) as i32),
            "items" => {
                if let Some(a) = align_from(value) {
                    self.align = a;
                }
            }
            "justify" => {
                if let Some(j) = justify_from(value) {
                    self.justify = j;
                }
            }
            "w" | "h" => {
                if let Some(sizing) = sizing_from(value, theme) {
                    if stem == "w" {
                        self.width = sizing;
                    } else {
                        self.height = sizing;
                    }
                }
            }
            _ => self.absorb_spacing(stem, value, theme),
        }
    }

    fn absorb_spacing(&mut self, stem: &str, value: &str, theme: &Theme) {
        let Some(px) = length(value, theme) else {
            return;
        };
        match stem {
            "gap" => self.gap = (px, px),
            "gap-x" => self.gap.0 = px,
            "gap-y" => self.gap.1 = px,
            "p" => self.padding = [px; 4],
            "px" => {
                self.padding[1] = px;
                self.padding[3] = px;
            }
            "py" => {
                self.padding[0] = px;
                self.padding[2] = px;
            }
            "pt" => self.padding[0] = px,
            "pr" => self.padding[1] = px,
            "pb" => self.padding[2] = px,
            "pl" => self.padding[3] = px,
            _ => {}
        }
    }

    /// Every utility this layout implies, in canonical order.
    ///
    /// `parent` is needed because `Fill` is not local — see
    /// [`Layout::fill_utility`]. A frame whose parent is the canvas root is
    /// given [`Axis::Row`], which is CSS's own default for a block context.
    ///
    /// Shorthands are used where they are exact: `p-4` when all four sides
    /// agree, `px`/`py` when the pairs do, and per-side only when they do not.
    /// Writing four `pt`/`pr`/`pb`/`pl` classes for a uniform padding would be
    /// correct and unreadable, and the file is read by people.
    #[must_use]
    pub fn utilities(&self, parent: Axis, theme: &Theme) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if !self.flex {
            return out;
        }
        out.push("flex".to_string());
        out.push(self.axis.utility().to_string());
        out.push(self.wrap.utility().to_string());

        if (self.gap.0 - self.gap.1).abs() < f32::EPSILON {
            out.push(spacing_utility("gap", self.gap.0, theme));
        } else {
            out.push(spacing_utility("gap-x", self.gap.0, theme));
            out.push(spacing_utility("gap-y", self.gap.1, theme));
        }

        let [top, right, bottom, left] = self.padding;
        let same = |a: f32, b: f32| (a - b).abs() < f32::EPSILON;
        if same(top, right) && same(right, bottom) && same(bottom, left) {
            out.push(spacing_utility("p", top, theme));
        } else if same(top, bottom) && same(left, right) {
            out.push(spacing_utility("px", right, theme));
            out.push(spacing_utility("py", top, theme));
        } else {
            out.push(spacing_utility("pt", top, theme));
            out.push(spacing_utility("pr", right, theme));
            out.push(spacing_utility("pb", bottom, theme));
            out.push(spacing_utility("pl", left, theme));
        }

        out.push(self.align.utility().to_string());
        out.push(self.justify.utility().to_string());
        out.push(sizing_utility(Dim::Width, self.width, parent, theme));
        out.push(sizing_utility(Dim::Height, self.height, parent, theme));
        out
    }

    /// The utility a `Fill` spells, given the parent's axis.
    ///
    /// Along the parent's main axis `Fill` is `flex-1`; across it, the child is
    /// already stretched by `items-stretch`, so the honest spelling is the
    /// explicit `w-full` / `h-full`.
    #[must_use]
    pub fn fill_utility(dim: Dim, parent: Axis) -> &'static str {
        match (dim, parent.is_horizontal()) {
            (Dim::Width, true) | (Dim::Height, false) => "flex-1",
            (Dim::Width, false) => "w-full",
            (Dim::Height, true) => "h-full",
        }
    }
}

/// Parse a length value to pixels, through the document's own theme.
///
/// `gap-4` is `--spacing-4` in **the file's** `@theme`, never in the editor's
/// chrome tokens: artwork does not follow the app theme, and a document whose
/// spacing came from our UI would lay out differently on a different build.
#[must_use]
pub fn length(value: &str, theme: &Theme) -> Option<f32> {
    if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        return px(inner);
    }
    if value == "0" {
        return Some(0.0);
    }
    theme.get(Namespace::Spacing, value).and_then(px)
}

/// A CSS length in pixels. `rem` is resolved at the CSS default of 16px.
pub fn px(raw: &str) -> Option<f32> {
    let raw = raw.trim();
    if let Some(n) = raw.strip_suffix("px") {
        return n.parse().ok();
    }
    if let Some(n) = raw.strip_suffix("rem") {
        return n.parse::<f32>().ok().map(|n| n * 16.0);
    }
    raw.parse().ok()
}

/// The utility that spells `px` pixels for a stem, preferring a theme token.
///
/// A file full of `p-[16px]` is a file ignoring its own design system, which is
/// the thing a token scale exists to prevent — so the theme is searched first
/// and the arbitrary value is the fallback, not the reverse.
#[must_use]
pub fn spacing_utility(stem: &str, value: f32, theme: &Theme) -> String {
    if let Some(token) = token_for(value, theme) {
        return alloc::format!("{stem}-{token}");
    }
    alloc::format!("{stem}-[{}px]", trim_float(value))
}

fn token_for(value: f32, theme: &Theme) -> Option<String> {
    theme
        .names(Namespace::Spacing)
        .into_iter()
        .find(|name| {
            theme
                .get(Namespace::Spacing, name)
                .and_then(px)
                .is_some_and(|px| (px - value).abs() < f32::EPSILON)
        })
        .map(ToString::to_string)
}

/// The class list with whole families removed: the clean spelling of
/// "this property is back to its default".
///
/// `drop` names utilities exactly (`absolute`) or stems by trailing dash
/// (`left-` takes `left-4` and `-left-4` both). Variant-carrying classes
/// stay: `md:absolute` is another breakpoint's answer and removing the base
/// must not eat it. Inert classes are untouched, as always (D-055).
#[must_use]
pub fn strip(classes: &ClassList, drop: &[&str]) -> ClassList {
    let keep: Vec<Class> = classes
        .accepted()
        .iter()
        .filter(|class| {
            if !class.variants.is_empty() {
                return true;
            }
            let utility = class.utility.strip_prefix('-').unwrap_or(&class.utility);
            !drop.iter().any(|d| match d.strip_suffix('-') {
                Some(stem) => {
                    utility == stem
                        || utility
                            .strip_prefix(stem)
                            .is_some_and(|rest| rest.starts_with('-'))
                }
                None => utility == *d,
            })
        })
        .cloned()
        .collect();
    ClassList::from_parts(keep, classes.inert().to_vec())
}

/// The radius utility for a pixel value: a `--radius-*` token when one
/// matches exactly, the arbitrary form otherwise. Zero is the absence of
/// the class, not `rounded-[0px]`.
#[must_use]
pub fn radius_utility(value: f32, theme: &Theme) -> Option<String> {
    if value <= 0.0 {
        return None;
    }
    let token = theme.names(Namespace::Radius).into_iter().find(|name| {
        theme
            .get(Namespace::Radius, name)
            .and_then(px)
            .is_some_and(|px| (px - value).abs() < f32::EPSILON)
    });
    Some(match token {
        Some(token) => alloc::format!("rounded-{token}"),
        None => alloc::format!("rounded-[{}px]", trim_float(value)),
    })
}

/// The opacity utility for a percentage: the fives scale when it lands on
/// one, the arbitrary form otherwise. Full opacity is the absence of the
/// class.
#[must_use]
pub fn opacity_utility(percent: f32) -> Option<String> {
    let percent = percent.clamp(0.0, 100.0);
    if (percent - 100.0).abs() < f32::EPSILON {
        return None;
    }
    let rounded = percent.round();
    if (percent - rounded).abs() < f32::EPSILON && rounded as i32 % 5 == 0 {
        return Some(alloc::format!("opacity-{}", rounded as i32));
    }
    Some(alloc::format!("opacity-[{}%]", trim_float(percent)))
}

/// `8` rather than `8.0`, because a class string is read by people.
fn trim_float(value: f32) -> String {
    let text = alloc::format!("{value}");
    match text.strip_suffix(".0") {
        Some(trimmed) => trimmed.to_string(),
        None => text,
    }
}

/// The utility that spells one axis's sizing.
///
/// `Hug` is `w-fit` rather than `w-auto`: both compute to the content size in a
/// flex container, and `fit` is the one whose name says what the designer chose.
#[must_use]
pub fn sizing_utility(dim: Dim, sizing: Sizing, parent: Axis, theme: &Theme) -> String {
    let stem = dim.stem();
    match sizing {
        Sizing::Hug => alloc::format!("{stem}-fit"),
        Sizing::Fill => Layout::fill_utility(dim, parent).to_string(),
        Sizing::Fixed(px) => {
            if let Some(token) = token_for(px, theme) {
                alloc::format!("{stem}-{token}")
            } else {
                alloc::format!("{stem}-[{}px]", trim_float(px))
            }
        }
    }
}

/// Apply `utilities` to `classes`, through the existing conflict rules.
///
/// Nothing here does string surgery on a class list. `gap-4` → `gap-6` replaces
/// because they share a conflict group, and `gap-6` beside `p-6` does not
/// because they do not — and that judgement lives in `conflict::merge`, which is
/// the only place replacement is decided.
///
/// A utility that is not in the subset is **dropped rather than appended**: the
/// write path is ours, so an unparseable utility is our bug and writing it would
/// turn a bug into document state.
#[must_use]
pub fn apply(classes: &ClassList, utilities: &[&str], theme: &Theme) -> ClassList {
    let joined = utilities.join(" ");
    let (over, report) = parse(&joined, theme);
    debug_assert!(
        report.rejects().is_empty(),
        "the write path must only produce classes in the subset: {joined} -> {:?}",
        report.rejects()
    );
    let merged: Vec<Class> = merge_with(classes.accepted(), over.accepted(), theme);
    ClassList::from_parts(merged, classes.inert().to_vec())
}

fn align_from(value: &str) -> Option<Align> {
    Some(match value {
        "start" => Align::Start,
        "center" => Align::Center,
        "end" => Align::End,
        "stretch" => Align::Stretch,
        "baseline" => Align::Baseline,
        _ => return None,
    })
}

fn justify_from(value: &str) -> Option<Justify> {
    Some(match value {
        "start" => Justify::Start,
        "center" => Justify::Center,
        "end" => Justify::End,
        "between" => Justify::Between,
        _ => return None,
    })
}

fn sizing_from(value: &str, theme: &Theme) -> Option<Sizing> {
    match value {
        "fit" | "min" | "max" | "auto" => Some(Sizing::Hug),
        "full" | "screen" => Some(Sizing::Fill),
        _ => length(value, theme).map(Sizing::Fixed),
    }
}
