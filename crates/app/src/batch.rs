//! Multi-select property editing: the one seam every batched write takes.
//!
//! **Every inspector control applies across the whole selection** (0046,
//! parity §7). The write paths used to reach for `selection().key()`, which
//! silently edited the first node and ignored the rest. They now build one
//! value per selected node, through the same per-node lowering a single
//! selection takes, and run the lot as a [`client::Command::SetMany`]: one
//! history entry, so one undo restores every node together.
//!
//! The seam is deliberately narrow. [`State::run_class_sets`] is the only
//! place a batched class write becomes a command, and a singleton batch
//! lowers to the plain `Set` a single selection always produced, so nothing
//! about the one-node editor changed shape.
//!
//! Mixed values follow the idiom the stroke width row already set: a reader
//! that feeds a control answers "Mixed" when the nodes disagree
//! ([`mixed`]), and a write-through replaces the value on all of them.

use crate::State;

/// Whether a numeric field disagrees across the selection.
///
/// `false` for a single selection, and for fields the node cannot answer
/// (a Hug width has no number on any of them). A field some nodes answer
/// and others do not is mixed too: showing one node's number over a
/// selection where it is not true of the rest is the lie this exists for.
pub(crate) fn mixed(editor: &client::Editor, field: crate::inspector::Field) -> bool {
    let nodes = editor.selection().nodes();
    if nodes.len() < 2 {
        return false;
    }
    let first = field.read(editor, nodes[0]);
    nodes[1..].iter().any(|node| {
        let value = field.read(editor, *node);
        match (first, value) {
            (Some(a), Some(b)) => (a - b).abs() > 0.01,
            (None, None) => false,
            _ => true,
        }
    })
}

/// Whether a sizing mode disagrees across the selection.
///
/// [`mixed`] compares numbers, and `Hug` against `Fill` is a disagreement
/// with no number on either side: both read `None` and would pass as
/// agreeing. The W and H fields show words for those modes, so this
/// compares the mode itself.
pub(crate) fn mixed_sizing(editor: &client::Editor, dim: doc::layout::Dim) -> bool {
    let nodes = editor.selection().nodes();
    if nodes.len() < 2 {
        return false;
    }
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let sizing = |node: crdt::NodeId| {
        let layout = client::layout::layout_of_with(
            editor,
            node,
            client::layout::parent_axis(editor, node, &theme),
            doc::Active::light(),
            &library,
            &theme,
        );
        if dim == doc::layout::Dim::Width {
            layout.width
        } else {
            layout.height
        }
    };
    let first = sizing(nodes[0]);
    nodes[1..].iter().any(|node| sizing(*node) != first)
}

impl State {
    /// Every selected node, in the order chosen.
    pub(crate) fn selection_nodes(&self) -> Vec<crdt::NodeId> {
        self.doc.editor.selection().nodes().to_vec()
    }

    /// One inspector change on every selected node, as one history step.
    ///
    /// The change lowers per node through `client::layout::class_for`, so a
    /// shared gap write merges into each node's own class list rather than
    /// levelling everything else the nodes disagree about.
    pub(crate) fn apply_change(&mut self, change: client::layout::Change) {
        self.apply_change_per_node(|_, _| Some(change));
    }

    /// The same, with the change decided per node: what a stepper needs,
    /// where each node moves one notch from its *own* value, and what lets
    /// a node the change does not apply to (a non-flex frame asked for a
    /// gap) sit the write out instead of blocking it.
    pub(crate) fn apply_change_per_node(
        &mut self,
        change_for: impl Fn(&client::Editor, crdt::NodeId) -> Option<client::layout::Change>,
    ) {
        let theme = crate::document::theme(&self.doc.editor);
        let sets: Vec<(crdt::NodeId, String, String)> = self
            .selection_nodes()
            .into_iter()
            .filter_map(|node| {
                let change = change_for(&self.doc.editor, node)?;
                Some((
                    node,
                    client::layout::CLASS.to_string(),
                    client::layout::class_for(&self.doc.editor, node, change, &theme),
                ))
            })
            .collect();
        self.run_class_sets(sets);
    }

    /// One whole-class write per selected node, as one history step.
    ///
    /// `value_for` returns the node's new class string, or `None` to leave
    /// that node out. A value identical to what the node already carries is
    /// dropped too, so a no-op write cannot become an undo step.
    pub(crate) fn set_class_on_selection(
        &mut self,
        value_for: impl Fn(&client::Editor, crdt::NodeId, &doc::theme::Theme) -> Option<String>,
    ) {
        let theme = crate::document::theme(&self.doc.editor);
        let sets: Vec<(crdt::NodeId, String, String)> = self
            .selection_nodes()
            .into_iter()
            .filter_map(|node| {
                let value = value_for(&self.doc.editor, node, &theme)?;
                let current = self
                    .doc
                    .editor
                    .document()
                    .get(node, client::layout::CLASS)
                    .unwrap_or_default();
                (value != current).then(|| (node, client::layout::CLASS.to_string(), value))
            })
            .collect();
        self.run_class_sets(sets);
    }

    /// Merge utilities into every selected node's own class list: the batch
    /// spelling of `client::layout::rewrite`.
    pub(crate) fn rewrite_selection(&mut self, utilities: &[&str]) {
        self.set_class_on_selection(|editor, node, theme| {
            Some(client::layout::rewrite(editor, node, utilities, theme))
        });
    }

    /// Family removal across variants on every selected node, like every
    /// remove: a `dark:shadow-` left behind would be a row that lies.
    pub(crate) fn strip_selection_everywhere(&mut self, families: &[&str]) {
        self.set_class_on_selection(|editor, node, _| {
            let current = editor.document().get(node, client::layout::CLASS)?;
            Some(crate::picker::drop_family_everywhere(current, families))
        });
    }

    /// Strip families in every variant, then merge utilities in, per node:
    /// the batch spelling of the kind-switch shape `effects.rs` needs.
    pub(crate) fn restrip_then(&mut self, families: &[&str], utilities: &[&str]) {
        self.set_class_on_selection(|editor, node, theme| {
            let current = editor
                .document()
                .get(node, client::layout::CLASS)
                .unwrap_or_default();
            let stripped = crate::picker::drop_family_everywhere(current, families);
            let (classes, _) = doc::class::parse(&stripped, theme);
            Some(doc::layout::apply(&classes, utilities, theme).text())
        });
    }

    /// Run prepared property writes as one step, and log them for the agent.
    ///
    /// **The only place a batched write becomes a command.** A singleton
    /// lowers to the plain `Set` a single selection always produced, so the
    /// one-node editor keeps its exact history behaviour, coalescing
    /// included.
    pub(crate) fn run_class_sets(&mut self, mut sets: Vec<(crdt::NodeId, String, String)>) {
        let command = match sets.len() {
            0 => return,
            1 => {
                let (node, key, value) = sets.remove(0);
                client::Command::Set { node, key, value }
            }
            _ => client::Command::SetMany { sets },
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }
}

#[cfg(test)]
#[path = "batch_tests.rs"]
mod batch_tests;
