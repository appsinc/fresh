//! What the inspector's rows are, and how one step moves.
//!
//! Split from `live.rs` when it crossed the 800-line cap, and the seam is a
//! real one: everything here answers *"which control is focused and what does
//! the next value look like"*, and nothing here touches a key, a view or a
//! scene.
//!
//! The one invariant worth stating is that [`focus_rows`] is read by **both**
//! the key handler and the two panels that draw. Two lists that agreed by luck
//! is exactly how a drawn row and an edited row drift apart, which they did
//! here once already — a test harness indexed `Field::ALL` after variant rows
//! joined the order, and kept passing while asserting nothing it claimed.

use crate::State;

/// What `Tab` is currently on.
///
/// One order across both panels, so `Tab` walks the whole inspector rather than
/// one section of it. Variants come first because they come first on screen,
/// and the drawn row and the edited row are the same row by construction —
/// both read this list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Focus {
    Variant(String),
    Layout(Field),
}

/// Every focusable row for the current selection, in screen order.
#[must_use]
pub(crate) fn focus_rows(editor: &client::Editor) -> Vec<Focus> {
    let mut out: Vec<Focus> = Vec::new();
    if let Some(node) = editor.selection().key() {
        let library = client::component::library(editor);
        if let Some(tree) = client::component::component_of(editor, node, &library) {
            out.extend(
                client::component::axes(editor, node, tree)
                    .into_iter()
                    .map(|axis| Focus::Variant(axis.name)),
            );
        }
    }
    out.extend(Field::ALL.iter().copied().map(Focus::Layout));
    out
}

/// How many rows `Tab` cycles through. Never zero: the layout fields are
/// always there, so the modulo is always safe.
pub(crate) fn focus_len(s: &State) -> usize {
    focus_rows(&s.doc.editor).len()
}

pub(crate) fn focused(s: &State) -> Option<Focus> {
    focus_rows(&s.doc.editor).get(s.field).cloned()
}

/// The next value in a closed set, wrapping.
pub(crate) fn cycle_value(values: &[String], current: &str, forward: bool) -> String {
    let at = values.iter().position(|v| v == current).unwrap_or(0);
    let next = if forward {
        (at + 1) % values.len()
    } else {
        (at + values.len() - 1) % values.len()
    };
    values[next].clone()
}

/// One row of D-29's AUTO LAYOUT panel.
///
/// The order is the artboard's, so the focused row and the drawn row are the
/// same row by construction rather than by two lists agreeing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Direction,
    Gap,
    Padding,
    Align,
    Width,
    Height,
    Opacity,
    Radius,
    X,
    Y,
    /// D-29's unlinked padding diamond, one field per side. Appended after
    /// the originals so every existing focus index stays what it was.
    PadTop,
    PadRight,
    PadBottom,
    PadLeft,
    /// The angle in the Position block. Not a `Change`: rotation has its
    /// own write path (`rotate.rs`), and `step_layout` routes it there.
    Rotation,
    /// D-29b's min and max bounds, visible once the size menu sets one.
    MinW,
    MaxW,
    MinH,
    MaxH,
    /// D-29b's Order field: the child's place among its siblings.
    Order,
    /// D-29b's per-corner radii, by `client::radius`'s order: tl, tr, br, bl.
    CornerTL,
    CornerTR,
    CornerBR,
    CornerBL,
    /// D-31's W field on the stroke row.
    StrokeWidth,
    /// D-29b's stroke sides popover, CSS order.
    StrokeTop,
    StrokeRight,
    StrokeBottom,
    StrokeLeft,
    /// D-18's Typography fields, appended so every existing focus index
    /// stays what it was. Leading reads and writes the line height in px;
    /// Tracking the letter spacing in px, negative allowed.
    Leading,
    Tracking,
    /// Grid mode (D-054), appended for the same reason. Columns and Rows are
    /// the track counts; FitMin is the auto-fit template's minimum width,
    /// live only while the Fit columns toggle is on.
    GridCols,
    GridRows,
    FitMin,
    /// A grid child's spans, shown when the parent is a grid.
    ColSpan,
    RowSpan,
}

impl Field {
    pub(crate) const ALL: &'static [Self] = &[
        Self::Direction,
        Self::Gap,
        Self::Padding,
        Self::Align,
        Self::Width,
        Self::Height,
        Self::Opacity,
        Self::Radius,
        Self::X,
        Self::Y,
        Self::PadTop,
        Self::PadRight,
        Self::PadBottom,
        Self::PadLeft,
        Self::Rotation,
        Self::MinW,
        Self::MaxW,
        Self::MinH,
        Self::MaxH,
        Self::Order,
        Self::CornerTL,
        Self::CornerTR,
        Self::CornerBR,
        Self::CornerBL,
        Self::StrokeWidth,
        Self::StrokeTop,
        Self::StrokeRight,
        Self::StrokeBottom,
        Self::StrokeLeft,
        Self::Leading,
        Self::Tracking,
        Self::GridCols,
        Self::GridRows,
        Self::FitMin,
        Self::ColSpan,
        Self::RowSpan,
    ];

    /// How far one press of `[` or `]` moves a length, in pixels.
    ///
    /// Four, because every spacing scale in use is a multiple of it, so a step
    /// lands on a token rather than on an arbitrary value most of the time.
    const STEP: f32 = 4.0;

    /// The change this field makes, one notch in `forward`'s direction.
    ///
    /// `None` when there is nothing to change — a frame that is not auto layout
    /// has no direction to cycle, and inventing one would be an edit the user
    /// did not ask for.
    /// The value the field currently shows, for a scrub to measure from.
    /// `None` for closed sets and for anything a drag cannot honestly move
    /// (a Hug width has no number until it is fixed).
    pub(crate) fn read(self, editor: &client::Editor, node: crdt::NodeId) -> Option<f32> {
        let theme = crate::document::theme(editor);
        match self {
            Self::Direction | Self::Align => None,
            Self::Opacity => Some(crate::document::appearance_of(editor, node).0),
            Self::Radius => Some(crate::document::appearance_of(editor, node).1),
            Self::X => crate::position::info(editor, node)
                .editable
                .then(|| crate::position::info(editor, node).x.parse().ok())
                .flatten(),
            Self::Y => crate::position::info(editor, node)
                .editable
                .then(|| crate::position::info(editor, node).y.parse().ok())
                .flatten(),
            Self::CornerTL | Self::CornerTR | Self::CornerBR | Self::CornerBL => {
                Some(crate::document::radii_of(editor, node)[self.corner()?])
            }
            Self::StrokeWidth => {
                let library = client::component::library(editor);
                let (_, widths) = client::paint::stroke_with(
                    editor,
                    node,
                    doc::Active::light(),
                    &library,
                    &theme,
                )?;
                // The W field is the uniform handle; four disagreeing sides
                // read as their widest, which is what a nudge then levels.
                Some(widths[0].max(widths[1]).max(widths[2]).max(widths[3]))
            }
            Self::StrokeTop | Self::StrokeRight | Self::StrokeBottom | Self::StrokeLeft => {
                let library = client::component::library(editor);
                let (_, widths) = client::paint::stroke_with(
                    editor,
                    node,
                    doc::Active::light(),
                    &library,
                    &theme,
                )?;
                Some(widths[self.stroke_side()? as usize])
            }
            Self::Leading | Self::Tracking => {
                let library = client::component::library(editor);
                let run =
                    client::layout::text_of(editor, node, doc::Active::light(), &library, &theme)?;
                Some(match self {
                    Self::Leading => run
                        .leading
                        .unwrap_or_else(|| typeset::line_height(run.face, run.size)),
                    _ => run.tracking,
                })
            }
            Self::Rotation => Some(crate::rotate::own_degrees(
                editor,
                node,
                doc::Active::light(),
                &client::component::library(editor),
                &theme,
            )),
            _ => {
                let layout = client::layout::layout_of_with(
                    editor,
                    node,
                    client::layout::parent_axis(editor, node, &theme),
                    doc::Active::light(),
                    &client::component::library(editor),
                    &theme,
                );
                // A grid child's own placement reads off its classes whatever
                // the node itself is, so the guard below stays container-only.
                if matches!(self, Self::ColSpan | Self::RowSpan) {
                    let span = if self == Self::ColSpan {
                        layout.col_span
                    } else {
                        layout.row_span
                    };
                    return match span {
                        Some(doc::layout::Span::Count(n)) => Some(f32::from(n)),
                        _ => None,
                    };
                }
                if !layout.flex && !layout.grid {
                    return None;
                }
                match self {
                    Self::GridCols => match layout.grid_cols {
                        Some(doc::layout::GridTracks::Count(n)) => Some(f32::from(n)),
                        _ => None,
                    },
                    Self::GridRows => match layout.grid_rows {
                        Some(doc::layout::GridTracks::Count(n)) => Some(f32::from(n)),
                        _ => None,
                    },
                    Self::FitMin => match layout.grid_cols {
                        Some(doc::layout::GridTracks::AutoFit(px)) => Some(px),
                        _ => None,
                    },
                    Self::Gap => Some(layout.gap.0),
                    Self::Padding => Some(layout.padding[0]),
                    Self::PadTop | Self::PadRight | Self::PadBottom | Self::PadLeft => {
                        Some(layout.padding[self.side()? as usize])
                    }
                    Self::Width => match layout.width {
                        doc::layout::Sizing::Fixed(px) => Some(px),
                        _ => None,
                    },
                    Self::Height => match layout.height {
                        doc::layout::Sizing::Fixed(px) => Some(px),
                        _ => None,
                    },
                    Self::MinW | Self::MaxW | Self::MinH | Self::MaxH => {
                        let (dim, max) = self.bound()?;
                        bound_of(&layout, dim, max)
                    }
                    Self::Order => Some(layout.order.unwrap_or(0) as f32),
                    _ => None,
                }
            }
        }
    }

    /// Which bound a min/max field writes, `None` for every other field.
    pub(crate) const fn bound(self) -> Option<(doc::layout::Dim, bool)> {
        use doc::layout::Dim;
        match self {
            Self::MinW => Some((Dim::Width, false)),
            Self::MaxW => Some((Dim::Width, true)),
            Self::MinH => Some((Dim::Height, false)),
            Self::MaxH => Some((Dim::Height, true)),
            _ => None,
        }
    }

    /// The corner a radius field writes, as `client::radius`'s index.
    pub(crate) const fn corner(self) -> Option<usize> {
        match self {
            Self::CornerTL => Some(0),
            Self::CornerTR => Some(1),
            Self::CornerBR => Some(2),
            Self::CornerBL => Some(3),
            _ => None,
        }
    }

    /// The stroke side a width field writes, `None` for every other field.
    pub(crate) const fn stroke_side(self) -> Option<doc::layout::Side> {
        use doc::layout::Side;
        match self {
            Self::StrokeTop => Some(Side::Top),
            Self::StrokeRight => Some(Side::Right),
            Self::StrokeBottom => Some(Side::Bottom),
            Self::StrokeLeft => Some(Side::Left),
            _ => None,
        }
    }

    /// The edge a padding-side field writes, `None` for every other field.
    pub(crate) const fn side(self) -> Option<doc::layout::Side> {
        use doc::layout::Side;
        match self {
            Self::PadTop => Some(Side::Top),
            Self::PadRight => Some(Side::Right),
            Self::PadBottom => Some(Side::Bottom),
            Self::PadLeft => Some(Side::Left),
            _ => None,
        }
    }

    pub(crate) fn step(
        self,
        editor: &client::Editor,
        node: crdt::NodeId,
        forward: bool,
        theme: &doc::theme::Theme,
    ) -> Option<client::layout::Change> {
        use client::layout::Change;
        use doc::layout::{Align, Axis, Dim};

        // Rotation is not a layout change; `step_layout` writes it through
        // `apply_rotation` before ever asking here.
        if self == Self::Rotation {
            return None;
        }
        // X and Y nudge an absolute node's insets; a flow child's position
        // belongs to its parent and the keys answer nothing.
        if matches!(self, Self::X | Self::Y) {
            let info = crate::position::info(editor, node);
            if !info.editable {
                return None;
            }
            let step = if forward { Self::STEP } else { -Self::STEP };
            return Some(match self {
                Self::X => Change::InsetX(info.x.parse::<f32>().unwrap_or(0.0) + step),
                _ => Change::InsetY(info.y.parse::<f32>().unwrap_or(0.0) + step),
            });
        }

        if self == Self::StrokeWidth {
            let current = self.read(editor, node).unwrap_or(0.0);
            let step = if forward { 1.0 } else { -1.0 };
            return Some(client::layout::Change::StrokeWidth(
                (current + step).max(0.0),
            ));
        }
        if let Some(side) = self.stroke_side() {
            let current = self.read(editor, node).unwrap_or(0.0);
            let step = if forward { 1.0 } else { -1.0 };
            return Some(client::layout::Change::StrokeSide(
                side,
                (current + step).max(0.0),
            ));
        }
        // The typography fields move the resolved value by one honest notch:
        // a pixel of leading, half a pixel of tracking (the em steps designers
        // actually use land on halves at UI sizes). Tracking may go negative.
        if matches!(self, Self::Leading | Self::Tracking) {
            let current = self.read(editor, node)?;
            return Some(match self {
                Self::Leading => {
                    let step = if forward { 1.0 } else { -1.0 };
                    Change::Leading(Some((current + step).max(1.0)))
                }
                _ => {
                    let step = if forward { 0.5 } else { -0.5 };
                    Change::Tracking(Some(current + step))
                }
            });
        }
        // A corner is appearance too: any node has four of them.
        if let Some(corner) = self.corner() {
            let radii = crate::document::radii_of(editor, node);
            let step = if forward { Self::STEP } else { -Self::STEP };
            return Some(Change::Corner(corner, (radii[corner] + step).max(0.0)));
        }
        // Appearance applies to any node; only the layout fields below need
        // a flex container behind them.
        if matches!(self, Self::Opacity | Self::Radius) {
            let (opacity, radius) = crate::document::appearance_of(editor, node);
            return Some(match self {
                Self::Opacity => Change::Opacity(
                    (opacity + if forward { 10.0 } else { -10.0 }).clamp(0.0, 100.0),
                ),
                _ => Change::Radius(
                    (radius + if forward { Self::STEP } else { -Self::STEP }).max(0.0),
                ),
            });
        }

        let parent = client::layout::parent_axis(editor, node, theme);
        // Edits read the **base** layout, not the resolved one: changing the
        // gap while previewing dark mode changes the gap, it does not author a
        // `dark:` override. That is the variant matrix's job (D-33).
        let layout = client::layout::layout_of_with(
            editor,
            node,
            parent,
            doc::Active::light(),
            &client::component::library(editor),
            theme,
        );
        // A grid child's spans answer off its own classes, before the
        // container guard: a span is meaningful whatever the node itself is.
        if matches!(self, Self::ColSpan | Self::RowSpan) {
            use doc::layout::Span;
            let (span, max) = if self == Self::ColSpan {
                (layout.col_span, 12)
            } else {
                (layout.row_span, 6)
            };
            let current = match span {
                Some(Span::Count(n)) => i32::from(n),
                Some(Span::Full) => max,
                None => 0,
            };
            let next = (current + if forward { 1 } else { -1 }).clamp(0, max);
            let next = u16::try_from(next).ok().filter(|n| *n > 0);
            return Some(if self == Self::ColSpan {
                Change::ColSpan(next)
            } else {
                Change::RowSpan(next)
            });
        }
        if !layout.flex && !layout.grid {
            return None;
        }
        // In grid mode the segments own the mode switch: a bracket nudge on
        // the Direction row must not silently convert the frame back to flex.
        if layout.grid && self == Self::Direction {
            return None;
        }
        if matches!(self, Self::GridCols | Self::GridRows | Self::FitMin) {
            use doc::layout::GridTracks;
            if !layout.grid {
                return None;
            }
            return Some(match self {
                Self::GridCols => {
                    let n = match layout.grid_cols {
                        Some(GridTracks::Count(n)) => i32::from(n),
                        _ => 2,
                    };
                    let next = (n + if forward { 1 } else { -1 }).clamp(1, 12);
                    Change::GridCols(u16::try_from(next).unwrap_or(1))
                }
                Self::GridRows => {
                    let n = match layout.grid_rows {
                        Some(GridTracks::Count(n)) => i32::from(n),
                        _ => 0,
                    };
                    let next = (n + if forward { 1 } else { -1 }).clamp(0, 6);
                    Change::GridRows(u16::try_from(next).ok().filter(|n| *n > 0))
                }
                _ => {
                    // Live only while the auto-fit template stands; the Fit
                    // toggle is what turns it on.
                    let Some(GridTracks::AutoFit(px)) = layout.grid_cols else {
                        return None;
                    };
                    let step = if forward { Self::STEP } else { -Self::STEP };
                    Change::FitColumns((px + step).max(1.0))
                }
            });
        }
        let nudge = |value: f32| (value + if forward { Self::STEP } else { -Self::STEP }).max(0.0);

        Some(match self {
            Self::Direction => Change::Direction(cycle(
                &[
                    Axis::Row,
                    Axis::Column,
                    Axis::RowReverse,
                    Axis::ColumnReverse,
                ],
                layout.axis,
                forward,
            )),
            Self::Gap => Change::Gap(nudge(layout.gap.0)),
            Self::Padding => Change::Padding(nudge(layout.padding[0])),
            Self::PadTop | Self::PadRight | Self::PadBottom | Self::PadLeft => {
                let side = self.side().expect("a padding side");
                Change::PaddingSide(side, nudge(layout.padding[side as usize]))
            }
            Self::MinW | Self::MaxW | Self::MinH | Self::MaxH => {
                let (dim, max) = self.bound().expect("a bound");
                let current = bound_of(&layout, dim, max).unwrap_or(0.0);
                let next = nudge(current);
                Change::Limit {
                    dim,
                    max,
                    px: (next > 0.0).then_some(next),
                }
            }
            Self::Order => {
                let next = layout.order.unwrap_or(0) + if forward { 1 } else { -1 };
                Change::Order((next >= 0).then_some(next.clamp(0, 12)))
            }
            Self::Align => Change::Align(cycle(
                &[
                    Align::Start,
                    Align::Center,
                    Align::End,
                    Align::Stretch,
                    Align::Baseline,
                ],
                layout.align,
                forward,
            )),
            Self::Width => Change::Size(Dim::Width, size_step(layout.width, forward)),
            Self::Height => Change::Size(Dim::Height, size_step(layout.height, forward)),
            // Answered above, before the flex guard.
            Self::Opacity
            | Self::Radius
            | Self::X
            | Self::Y
            | Self::Rotation
            | Self::CornerTL
            | Self::CornerTR
            | Self::CornerBR
            | Self::CornerBL
            | Self::StrokeWidth
            | Self::StrokeTop
            | Self::StrokeRight
            | Self::StrokeBottom
            | Self::StrokeLeft
            | Self::Leading
            | Self::Tracking
            | Self::GridCols
            | Self::GridRows
            | Self::FitMin
            | Self::ColSpan
            | Self::RowSpan => return None,
        })
    }
}

/// The min or max the layout carries for one dimension.
pub(crate) fn bound_of(
    layout: &doc::layout::Layout,
    dim: doc::layout::Dim,
    max: bool,
) -> Option<f32> {
    use doc::layout::Dim;
    match (dim, max) {
        (Dim::Width, false) => layout.min_width,
        (Dim::Width, true) => layout.max_width,
        (Dim::Height, false) => layout.min_height,
        (Dim::Height, true) => layout.max_height,
    }
}

/// The next member of a closed set, wrapping.
///
/// Wrapping is right here and clamping was right for the layer tree: a set of
/// six alignment keywords has no meaningful "end", and a tree does.
fn cycle<T: PartialEq + Copy>(all: &[T], current: T, forward: bool) -> T {
    let at = all.iter().position(|v| *v == current).unwrap_or(0);
    let next = if forward {
        (at + 1) % all.len()
    } else {
        (at + all.len() - 1) % all.len()
    };
    all[next]
}

/// Hug → Fill → a length, and back.
///
/// Stepping *off* `Fixed` goes to `Hug` rather than to zero, because a fixed
/// size shrinking to nothing is a layer that vanishes, and the control a
/// designer reached for was "stop being fixed".
fn size_step(current: doc::layout::Sizing, forward: bool) -> doc::layout::Sizing {
    use doc::layout::Sizing;
    match (current, forward) {
        (Sizing::Hug, true) => Sizing::Fill,
        (Sizing::Fill, true) => Sizing::Fixed(80.0),
        (Sizing::Fixed(px), true) => Sizing::Fixed(px + Field::STEP),
        (Sizing::Fixed(px), false) if px > Field::STEP => Sizing::Fixed(px - Field::STEP),
        (Sizing::Fixed(_), false) => Sizing::Hug,
        (Sizing::Fill, false) => Sizing::Hug,
        (Sizing::Hug, false) => Sizing::Fill,
    }
}

impl Field {
    /// The change that sets this field to an exact value: what typing a
    /// number means, where `[`/`]` mean one notch.
    ///
    /// Only the numeric fields answer; Direction and Align are closed sets
    /// a number cannot name. Negative input clamps to zero, the same floor
    /// the nudge keeps.
    pub(crate) fn set_to(
        self,
        editor: &client::Editor,
        node: crdt::NodeId,
        value: f32,
        theme: &doc::theme::Theme,
    ) -> Option<client::layout::Change> {
        use client::layout::Change;
        use doc::layout::{Dim, Sizing};

        // Insets may be negative: a pinned badge hangs past its parent's
        // corner on purpose. Everything after this clamps at zero.
        if self == Self::Rotation {
            return None;
        }
        if matches!(self, Self::X | Self::Y) {
            if !crate::position::info(editor, node).editable {
                return None;
            }
            return Some(match self {
                Self::X => Change::InsetX(value),
                _ => Change::InsetY(value),
            });
        }
        // Tracking is the one field a negative number means something in.
        if self == Self::Tracking {
            return Some(Change::Tracking(Some(value)));
        }
        let value = value.max(0.0);
        if self == Self::Leading {
            return Some(Change::Leading(Some(value)));
        }
        if self == Self::StrokeWidth {
            return Some(client::layout::Change::StrokeWidth(value));
        }
        if let Some(side) = self.stroke_side() {
            return Some(client::layout::Change::StrokeSide(side, value));
        }
        if let Some(corner) = self.corner() {
            return Some(client::layout::Change::Corner(corner, value));
        }
        if matches!(self, Self::Opacity | Self::Radius) {
            return Some(match self {
                Self::Opacity => Change::Opacity(value.min(100.0)),
                _ => Change::Radius(value),
            });
        }

        let parent = client::layout::parent_axis(editor, node, theme);
        let layout = client::layout::layout_of_with(
            editor,
            node,
            parent,
            doc::Active::light(),
            &client::component::library(editor),
            theme,
        );
        // Spans answer off the child's own classes, before the container
        // guard, like `step` does.
        if matches!(self, Self::ColSpan | Self::RowSpan) {
            let max = if self == Self::ColSpan { 12 } else { 6 };
            let n = (value as i32).clamp(0, max);
            let next = u16::try_from(n).ok().filter(|n| *n > 0);
            return Some(if self == Self::ColSpan {
                Change::ColSpan(next)
            } else {
                Change::RowSpan(next)
            });
        }
        if !layout.flex && !layout.grid {
            return None;
        }
        Some(match self {
            Self::GridCols => Change::GridCols((value as i32).clamp(1, 12) as u16),
            Self::GridRows => {
                let n = (value as i32).clamp(0, 6);
                Change::GridRows(u16::try_from(n).ok().filter(|n| *n > 0))
            }
            Self::FitMin => Change::FitColumns(value.max(1.0)),
            Self::Gap => Change::Gap(value),
            Self::Padding => Change::Padding(value),
            Self::PadTop | Self::PadRight | Self::PadBottom | Self::PadLeft => {
                Change::PaddingSide(self.side().expect("a padding side"), value)
            }
            Self::MinW | Self::MaxW | Self::MinH | Self::MaxH => {
                let (dim, max) = self.bound().expect("a bound");
                Change::Limit {
                    dim,
                    max,
                    px: (value > 0.0).then_some(value),
                }
            }
            Self::Order => Change::Order((value >= 0.0).then(|| (value as i32).clamp(0, 12))),
            Self::Width => Change::Size(Dim::Width, Sizing::Fixed(value)),
            Self::Height => Change::Size(Dim::Height, Sizing::Fixed(value)),
            Self::Direction
            | Self::Align
            | Self::Opacity
            | Self::Radius
            | Self::X
            | Self::Y
            | Self::Rotation
            | Self::CornerTL
            | Self::CornerTR
            | Self::CornerBR
            | Self::CornerBL
            | Self::StrokeWidth
            | Self::StrokeTop
            | Self::StrokeRight
            | Self::StrokeBottom
            | Self::StrokeLeft
            | Self::Leading
            | Self::Tracking
            | Self::ColSpan
            | Self::RowSpan => {
                return None;
            }
        })
    }

    /// Whether typing a number into this field means anything.
    pub(crate) const fn numeric(self) -> bool {
        !matches!(self, Self::Direction | Self::Align)
    }
}

/// The arithmetic a numeric field accepts. Split to `inspector_eval.rs`
/// at the 800-line cap; the grammar and its tests moved whole.
#[path = "inspector_eval.rs"]
mod inspector_eval;
pub(crate) use inspector_eval::eval;
