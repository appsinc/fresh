//! The write half of the layout seam: a field edit becomes a class string.
//!
//! Split from `layout.rs` at the 800-line cap. Nothing changed in the move:
//! every control still lowers to utilities the subset accepts, through one
//! merge, so undo, sync and MCP see the same edit.

use alloc::string::{String, ToString};

use crdt::NodeId;
use doc::class::parse;
use doc::layout::{Align, Axis, Justify, Side, Sizing, Wrap};
use doc::theme::Theme;

use super::{CLASS, parent_axis};
use crate::editor::Editor;

/// The class string a layout change produces for a node.
///
/// Returns the whole `className`, because that is what a [`crate::Command::Set`]
/// carries. The merge is `doc`'s — `gap-4` → `gap-6` replaces, `p-6` survives —
/// and nothing here does string surgery on a class list.
#[must_use]
pub fn rewrite(editor: &Editor, node: NodeId, utilities: &[&str], theme: &Theme) -> String {
    let class = editor.document().get(node, CLASS).unwrap_or_default();
    let (classes, _) = parse(class, theme);
    doc::layout::apply(&classes, utilities, theme).text()
}

/// The node's class string with whole families removed: what unchecking a
/// toggle writes, so a turned-off absolute leaves no stale insets behind.
#[must_use]
pub fn without(editor: &Editor, node: NodeId, drop: &[&str], theme: &Theme) -> String {
    let class = editor.document().get(node, CLASS).unwrap_or_default();
    let (classes, _) = parse(class, theme);
    doc::layout::strip(&classes, drop).text()
}

/// Strip whole families, then merge utilities in: the one shape every
/// toggle-like write shares, where turning something on must also remove
/// what it replaces. Public because the constraints pad composes its own
/// drop and apply lists per anchor choice.
pub fn reshape(
    editor: &Editor,
    node: NodeId,
    drop: &[&str],
    utilities: &[&str],
    theme: &Theme,
) -> String {
    let class = editor.document().get(node, CLASS).unwrap_or_default();
    let (classes, _) = parse(class, theme);
    let stripped = doc::layout::strip(&classes, drop);
    doc::layout::apply(&stripped, utilities, theme).text()
}

/// The class string that puts an absolute node at `x`,`y` in its parent.
///
/// A drag re-anchors to the top-left corner, so the opposite anchors go:
/// keeping a `right-` beside the new `left-` would over-constrain the box
/// and stretch it instead of moving it.
#[must_use]
pub fn place(editor: &Editor, node: NodeId, x: f32, y: f32, theme: &Theme) -> String {
    let left = doc::layout::spacing_utility("left", x, theme);
    let top = doc::layout::spacing_utility("top", y, theme);
    reshape(
        editor,
        node,
        &["right-", "bottom-", "inset-", "inset-x-", "inset-y-"],
        &[left.as_str(), top.as_str()],
        theme,
    )
}

/// One edit the inspector can make.
///
/// Enumerable on purpose: every variant lowers to utilities that
/// `0004-tailwind-subset.md` §3 already accepts, so a control that cannot be
/// written here is a control that cannot be serialised, and that is a design
/// problem to settle rather than a case to special-case later.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    Direction(Axis),
    Wrap(Wrap),
    /// Both axes. A per-axis gap is `gap-x`/`gap-y` and is the same shape.
    Gap(f32),
    /// All four sides.
    Padding(f32),
    /// One side, for D-29's unlinked padding diamond.
    PaddingSide(Side, f32),
    Align(Align),
    Justify(Justify),
    /// D-29's nine-dot pad: one press sets both axes at once, so it is one
    /// undo step rather than two.
    Anchor(Align, Justify),
    Size(doc::layout::Dim, Sizing),
    /// A min or max bound on one dimension. `None` clears it: "Not set" is
    /// the absence of the class, never a zero.
    Limit {
        dim: doc::layout::Dim,
        max: bool,
        px: Option<f32>,
    },
    /// A child's own cross-axis override. `None` is Auto: no class at all.
    AlignSelf(Option<Align>),
    /// A child's place among its siblings. `None` clears it back to the
    /// document order.
    Order(Option<i32>),
    /// One corner's radius, by `client::radius`'s index: tl, tr, br, bl.
    Corner(usize, f32),
    /// One side of the stroke (D-29b's sides popover): border-t-N and kin,
    /// Tailwind's bare-pixel integers.
    StrokeSide(Side, f32),
    /// The stroke's uniform width. Zero writes border-0, a visible nothing
    /// that keeps the colour class beside it, which is what the W field
    /// dropping to 0 should mean; removing the stroke is the row's minus.
    StrokeWidth(f32),
    /// Appearance, through the same pipe: a field edit is a class write
    /// whatever section it lives in.
    Opacity(f32),
    Radius(f32),
    /// An absolute node's own position: the left and top insets.
    InsetX(f32),
    InsetY(f32),
    /// Convert the container to grid layout (D-054). Gap and padding carry
    /// over untouched because they are the same families; the flex spellings
    /// it replaces are stripped rather than left inert on a grid.
    GridMode,
    /// The column count stepper. Writes `grid-cols-N`, replacing the
    /// auto-fit template when one stands, because the two share a family.
    GridCols(u16),
    /// The row count stepper. `None` clears back to auto rows, which is the
    /// absence of the class, never `grid-rows-0`.
    GridRows(Option<u16>),
    /// "Fit columns, min width N": the one auto-fit template, written as
    /// the arbitrary value the subset carves out for it.
    FitColumns(f32),
    /// A child's span, per axis. `None` is auto: no class at all.
    ColSpan(Option<u16>),
    RowSpan(Option<u16>),
    /// A grid child's own alignment override, both axes at once.
    PlaceSelf(Option<doc::layout::Place>),
    /// The text's line height, px. `None` clears the family: the face's
    /// natural height is the absence of the class, never a zero.
    Leading(Option<f32>),
    /// Letter spacing, px, negative allowed. `None` (and zero, which is
    /// CSS `normal`) clears the family.
    Tracking(Option<f32>),
    /// First-line paragraph indent, px. `None` clears the family.
    Indent(Option<f32>),
}

/// The command that applies `change` to `node`.
///
/// A layout edit is a [`crate::Command::Set`] on `class` and nothing more. There
/// is no layout-mutation path beside the command set, so undo, sync and MCP all
/// see the same edit — which is the property that makes "all edits go through
/// commands" worth having.
#[must_use]
pub fn change(editor: &Editor, node: NodeId, change: Change, theme: &Theme) -> crate::Command {
    set(node, class_for(editor, node, change, theme))
}

/// The same change on every node of a selection, as **one undo step**.
///
/// Each node gets its own value through the same [`class_for`] lowering the
/// single-node path takes, because the merge is into each node's own class
/// list: a shared gap write must not also level two different paddings.
#[must_use]
pub fn change_all(
    editor: &Editor,
    nodes: &[NodeId],
    change: Change,
    theme: &Theme,
) -> crate::Command {
    crate::Command::SetMany {
        sets: nodes
            .iter()
            .map(|node| (*node, CLASS.into(), class_for(editor, *node, change, theme)))
            .collect(),
    }
}

/// The class string `change` produces for `node`: the one lowering behind
/// both [`change`] and [`change_all`], so a single-node write and a batch
/// cannot come to serialise differently.
#[must_use]
pub fn class_for(editor: &Editor, node: NodeId, change: Change, theme: &Theme) -> String {
    // Edits are authored against the **base** layout, not the resolved one: a
    // designer changing the gap while previewing dark mode is editing the gap,
    // not creating a `dark:` override. Authoring a variant is the variant
    // matrix's job (D-33), and doing it implicitly here would write overrides
    // nobody asked for.
    let parent = parent_axis(editor, node, theme);
    // The writes that are not one utility: a direction choice also ends
    // wrapping, wrap implies a horizontal run (Figma's reading, and the only
    // one a designer expects), and the pad sets both axes in one step.
    let wraps: &[&str] = &["flex-wrap", "flex-nowrap", "flex-wrap-reverse"];
    // What a mode switch retires. Exact names, not stems: `flex-` as a stem
    // would also take a child's `flex-1`, which is not this container's
    // business. Container-level grid families go the other way.
    const FLEX_MODE: &[&str] = &[
        "flex",
        "inline-flex",
        "flex-row",
        "flex-row-reverse",
        "flex-col",
        "flex-col-reverse",
        "flex-wrap",
        "flex-nowrap",
        "flex-wrap-reverse",
    ];
    const GRID_MODE: &[&str] = &[
        "grid",
        "inline-grid",
        "grid-cols-",
        "grid-rows-",
        "place-items-",
        "place-content-",
        "auto-cols-",
        "auto-rows-",
    ];
    match change {
        Change::Direction(axis) => {
            // Pressing a flex direction while the frame is a grid is the way
            // back: the grid families go, and `flex` is written explicitly
            // because the conflict group replaces `grid` only when a display
            // class arrives to do it.
            if base_layout(editor, node, theme).grid {
                let drop: alloc::vec::Vec<&str> = GRID_MODE.iter().chain(wraps).copied().collect();
                return reshape(editor, node, &drop, &["flex", axis.utility()], theme);
            }
            return reshape(editor, node, wraps, &[axis.utility()], theme);
        }
        Change::GridMode => {
            // Keep the tracks a previous grid spell left behind; seed two
            // columns only when none stand, because a Grid press with no
            // columns would otherwise paint a single-column stack that does
            // not look like a mode change at all.
            let utility = match base_layout(editor, node, theme).grid_cols {
                Some(_) => None,
                None => Some("grid-cols-2"),
            };
            let mut apply: alloc::vec::Vec<&str> = alloc::vec!["grid"];
            apply.extend(utility);
            return reshape(editor, node, FLEX_MODE, &apply, theme);
        }
        Change::GridCols(n) => {
            let utility = alloc::format!("grid-cols-{}", n.clamp(1, 12));
            return rewrite(editor, node, &[utility.as_str()], theme);
        }
        Change::GridRows(rows) => {
            let value = match rows {
                Some(n) => {
                    let utility = alloc::format!("grid-rows-{}", n.clamp(1, 6));
                    rewrite(editor, node, &[utility.as_str()], theme)
                }
                None => reshape(editor, node, &["grid-rows-"], &[], theme),
            };
            return value;
        }
        Change::FitColumns(px) => {
            let min = (px.max(1.0).round()) as u32;
            let utility = alloc::format!("grid-cols-[repeat(auto-fit,minmax({min}px,1fr))]");
            return rewrite(editor, node, &[utility.as_str()], theme);
        }
        Change::ColSpan(span) => {
            let value = match span {
                Some(n) => {
                    let utility = alloc::format!("col-span-{}", n.clamp(1, 12));
                    rewrite(editor, node, &[utility.as_str()], theme)
                }
                None => reshape(editor, node, &["col-span-"], &[], theme),
            };
            return value;
        }
        Change::RowSpan(span) => {
            let value = match span {
                Some(n) => {
                    let utility = alloc::format!("row-span-{}", n.clamp(1, 6));
                    rewrite(editor, node, &[utility.as_str()], theme)
                }
                None => reshape(editor, node, &["row-span-"], &[], theme),
            };
            return value;
        }
        Change::PlaceSelf(place) => {
            let value = match place {
                Some(place) => {
                    let utility = alloc::format!("place-self-{}", place.word());
                    rewrite(editor, node, &[utility.as_str()], theme)
                }
                None => reshape(editor, node, &["place-self-"], &[], theme),
            };
            return value;
        }
        Change::Wrap(Wrap::None) => {
            return reshape(editor, node, wraps, &[], theme);
        }
        Change::Wrap(wrap) => {
            return reshape(editor, node, &[], &["flex-row", wrap.utility()], theme);
        }
        Change::Limit { dim, max, px } => {
            let stem = match (dim, max) {
                (doc::layout::Dim::Width, false) => "min-w",
                (doc::layout::Dim::Width, true) => "max-w",
                (doc::layout::Dim::Height, false) => "min-h",
                (doc::layout::Dim::Height, true) => "max-h",
            };
            let family = alloc::format!("{stem}-");
            return match px {
                Some(px) => {
                    let utility = doc::layout::spacing_utility(stem, px, theme);
                    rewrite(editor, node, &[utility.as_str()], theme)
                }
                None => reshape(editor, node, &[family.as_str()], &[], theme),
            };
        }
        Change::Anchor(align, justify) => {
            return reshape(
                editor,
                node,
                &[],
                &[align.utility(), justify.utility()],
                theme,
            );
        }
        Change::AlignSelf(align) => {
            let value = match align {
                Some(align) => {
                    let utility = match align {
                        Align::Start => "self-start",
                        Align::Center => "self-center",
                        Align::End => "self-end",
                        Align::Stretch => "self-stretch",
                        Align::Baseline => "self-baseline",
                    };
                    rewrite(editor, node, &[utility], theme)
                }
                None => reshape(editor, node, &["self-"], &[], theme),
            };
            return value;
        }
        Change::Order(order) => {
            let value = match order {
                Some(n) => {
                    let utility = alloc::format!("order-{}", n.clamp(0, 12));
                    reshape(editor, node, &["order-"], &[utility.as_str()], theme)
                }
                None => reshape(editor, node, &["order-"], &[], theme),
            };
            return value;
        }
        Change::Radius(px) => {
            // The uniform write also retires every per-corner and per-side
            // refinement: a designer typing one number means all four.
            let corners: &[&str] = &[
                "rounded-t-",
                "rounded-r-",
                "rounded-b-",
                "rounded-l-",
                "rounded-tl-",
                "rounded-tr-",
                "rounded-br-",
                "rounded-bl-",
            ];
            let utility =
                doc::layout::radius_utility(px, theme).unwrap_or_else(|| "rounded-none".into());
            return reshape(editor, node, corners, &[utility.as_str()], theme);
        }
        Change::StrokeSide(side, px) => {
            let stem = match side {
                Side::Top => "border-t",
                Side::Right => "border-r",
                Side::Bottom => "border-b",
                Side::Left => "border-l",
            };
            let px = px.max(0.0);
            let utility = if (px - px.round()).abs() < f32::EPSILON {
                alloc::format!("{stem}-{}", px.round() as u32)
            } else {
                alloc::format!("{stem}-[{px}px]")
            };
            return rewrite(editor, node, &[utility.as_str()], theme);
        }
        Change::StrokeWidth(px) => {
            // The uniform write retires the per-side refinements, the same
            // bargain the uniform radius strikes with its corners.
            let px = px.max(0.0);
            let utility = if (px - px.round()).abs() < f32::EPSILON {
                alloc::format!("border-{}", px.round() as u32)
            } else {
                alloc::format!("border-[{px}px]")
            };
            return reshape(
                editor,
                node,
                &["border-t-", "border-r-", "border-b-", "border-l-"],
                &[utility.as_str()],
                theme,
            );
        }
        Change::Corner(corner, px) => {
            let stem = match corner {
                0 => "rounded-tl",
                1 => "rounded-tr",
                2 => "rounded-br",
                _ => "rounded-bl",
            };
            let px = px.max(0.0);
            let utility = doc::layout::radius_utility(px, theme).map_or_else(
                || alloc::format!("{stem}-[0px]"),
                |uniform| uniform.replacen("rounded-", &alloc::format!("{stem}-"), 1),
            );
            return rewrite(editor, node, &[utility.as_str()], theme);
        }
        Change::Leading(px) => {
            return length_write(editor, node, "leading", px, theme);
        }
        Change::Tracking(px) => {
            // Zero is CSS `normal`, which is the absence of the class.
            let px = px.filter(|px| px.abs() >= 0.005);
            return length_write(editor, node, "tracking", px, theme);
        }
        Change::Indent(px) => {
            let px = px.filter(|px| *px > 0.0);
            return length_write(editor, node, "indent", px, theme);
        }
        _ => {}
    }
    let utility = match change {
        Change::Direction(_)
        | Change::Wrap(_)
        | Change::Anchor(..)
        | Change::Limit { .. }
        | Change::AlignSelf(_)
        | Change::Order(_)
        | Change::Corner(..)
        | Change::StrokeWidth(_)
        | Change::StrokeSide(..)
        | Change::Radius(_)
        | Change::Leading(_)
        | Change::Tracking(_)
        | Change::Indent(_)
        | Change::GridMode
        | Change::GridCols(_)
        | Change::GridRows(_)
        | Change::FitColumns(_)
        | Change::ColSpan(_)
        | Change::RowSpan(_)
        | Change::PlaceSelf(_) => {
            unreachable!("handled above")
        }
        Change::Gap(px) => doc::layout::spacing_utility("gap", px, theme),
        Change::Padding(px) => {
            // A uniform write also retires any per-side values: p-6 after a
            // pl-2 must mean all four sides, not three.
            let utility = doc::layout::spacing_utility("p", px, theme);
            return reshape(
                editor,
                node,
                &["pt-", "pr-", "pb-", "pl-", "px-", "py-"],
                &[utility.as_str()],
                theme,
            );
        }
        Change::PaddingSide(side, px) => doc::layout::spacing_utility(side.stem(), px, theme),
        Change::Align(align) => align.utility().into(),
        Change::Justify(justify) => justify.utility().into(),
        Change::Size(dim, sizing) => doc::layout::sizing_utility(dim, sizing, parent, theme),
        // Absence is the reset: full opacity and a square corner are the
        // class not being there, and `rewrite` removes the family when the
        // utility names its default.
        Change::Opacity(percent) => {
            doc::layout::opacity_utility(percent).unwrap_or_else(|| "opacity-100".to_string())
        }

        Change::InsetX(px) => doc::layout::spacing_utility("left", px, theme),
        Change::InsetY(px) => doc::layout::spacing_utility("top", px, theme),
    };
    rewrite(editor, node, &[utility.as_str()], theme)
}

/// The node's own base layout, resolved through the library: what a mode
/// switch inspects before deciding what to strip, read at the light base for
/// the same reason `change` writes there: a mode switch is not a variant
/// override (D-33).
fn base_layout(editor: &Editor, node: NodeId, theme: &Theme) -> doc::layout::Layout {
    super::layout_of_with(
        editor,
        node,
        parent_axis(editor, node, theme),
        doc::resolve::Active::light(),
        &crate::component::library(editor),
        theme,
    )
}

/// A typography length write: an arbitrary pixel value on `stem`, or the
/// family stripped when the value is the default. Arbitrary rather than a
/// token because the scrubbed number is exact; a matching token is the
/// Theme panel's business, not a guess made here.
fn length_write(
    editor: &Editor,
    node: NodeId,
    stem: &str,
    px: Option<f32>,
    theme: &Theme,
) -> String {
    let family = alloc::format!("{stem}-");
    match px {
        Some(px) => {
            let utility = if (px - px.round()).abs() < f32::EPSILON {
                alloc::format!("{stem}-[{}px]", px.round() as i64)
            } else {
                alloc::format!("{stem}-[{px}px]")
            };
            rewrite(editor, node, &[utility.as_str()], theme)
        }
        None => reshape(editor, node, &[family.as_str()], &[], theme),
    }
}

/// The one command shape every layout edit lowers to.
fn set(node: NodeId, value: String) -> crate::Command {
    crate::Command::Set {
        node,
        key: CLASS.into(),
        value,
    }
}
