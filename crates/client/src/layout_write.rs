//! The write half of the layout seam: a field edit becomes a class string.
//!
//! Split from `layout.rs` at the 800-line cap. Nothing changed in the move:
//! every control still lowers to utilities the subset accepts, through one
//! merge, so undo, sync and MCP see the same edit.

use alloc::string::{String, ToString};

use crdt::NodeId;
use doc::class::parse;
use doc::layout::{Align, Axis, Justify, Sizing, Wrap};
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

/// The class string that puts an absolute node at `x`,`y` in its parent.
///
/// A drag re-anchors to the top-left corner, so the opposite anchors go:
/// keeping a `right-` beside the new `left-` would over-constrain the box
/// and stretch it instead of moving it.
#[must_use]
pub fn place(editor: &Editor, node: NodeId, x: f32, y: f32, theme: &Theme) -> String {
    let class = editor.document().get(node, CLASS).unwrap_or_default();
    let (classes, _) = parse(class, theme);
    let anchored = doc::layout::strip(
        &classes,
        &["right-", "bottom-", "inset-", "inset-x-", "inset-y-"],
    );
    let left = doc::layout::spacing_utility("left", x, theme);
    let top = doc::layout::spacing_utility("top", y, theme);
    doc::layout::apply(&anchored, &[left.as_str(), top.as_str()], theme).text()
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
    Align(Align),
    Justify(Justify),
    Size(doc::layout::Dim, Sizing),
    /// Appearance, through the same pipe: a field edit is a class write
    /// whatever section it lives in.
    Opacity(f32),
    Radius(f32),
    /// An absolute node's own position: the left and top insets.
    InsetX(f32),
    InsetY(f32),
}

/// The command that applies `change` to `node`.
///
/// A layout edit is a [`crate::Command::Set`] on `class` and nothing more. There
/// is no layout-mutation path beside the command set, so undo, sync and MCP all
/// see the same edit — which is the property that makes "all edits go through
/// commands" worth having.
#[must_use]
pub fn change(editor: &Editor, node: NodeId, change: Change, theme: &Theme) -> crate::Command {
    // Edits are authored against the **base** layout, not the resolved one: a
    // designer changing the gap while previewing dark mode is editing the gap,
    // not creating a `dark:` override. Authoring a variant is the variant
    // matrix's job (D-33), and doing it implicitly here would write overrides
    // nobody asked for.
    let parent = parent_axis(editor, node, theme);
    let utility = match change {
        Change::Direction(axis) => axis.utility().into(),
        Change::Wrap(wrap) => wrap.utility().into(),
        Change::Gap(px) => doc::layout::spacing_utility("gap", px, theme),
        Change::Padding(px) => doc::layout::spacing_utility("p", px, theme),
        Change::Align(align) => align.utility().into(),
        Change::Justify(justify) => justify.utility().into(),
        Change::Size(dim, sizing) => doc::layout::sizing_utility(dim, sizing, parent, theme),
        // Absence is the reset: full opacity and a square corner are the
        // class not being there, and `rewrite` removes the family when the
        // utility names its default.
        Change::Opacity(percent) => {
            doc::layout::opacity_utility(percent).unwrap_or_else(|| "opacity-100".to_string())
        }
        Change::Radius(px) => {
            doc::layout::radius_utility(px, theme).unwrap_or_else(|| "rounded-none".to_string())
        }
        Change::InsetX(px) => doc::layout::spacing_utility("left", px, theme),
        Change::InsetY(px) => doc::layout::spacing_utility("top", px, theme),
    };
    crate::Command::Set {
        node,
        key: CLASS.into(),
        value: rewrite(editor, node, &[utility.as_str()], theme),
    }
}
