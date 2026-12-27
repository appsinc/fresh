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
}

impl Field {
    pub(crate) const ALL: &'static [Self] = &[
        Self::Direction,
        Self::Gap,
        Self::Padding,
        Self::Align,
        Self::Width,
        Self::Height,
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
    pub(crate) fn step(
        self,
        editor: &client::Editor,
        node: crdt::NodeId,
        forward: bool,
        theme: &doc::theme::Theme,
    ) -> Option<client::layout::Change> {
        use client::layout::Change;
        use doc::layout::{Align, Axis, Dim};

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
        if !layout.flex {
            return None;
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
        })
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
