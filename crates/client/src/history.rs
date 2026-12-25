//! Undo and redo, over this actor's edits only.
//!
//! **Presence-aware by construction** (`0008-collaboration.md`): undo affects
//! *your* edits, not a collaborator's. Nothing filters other actors out at undo
//! time, because nothing ever puts them on the stack — ops that arrive from the
//! network are applied to the document and never recorded here. That is the
//! difference between a property of the log and a feature bolted on later, and
//! it has to be true before there is a second actor to get it wrong with.
//!
//! ## Undo does not restore, it re-does the opposite
//!
//! There is no rewind. Undo is a *new edit* carrying a *new stamp* that happens
//! to invert an old one, and that is forced rather than chosen: a replica which
//! un-applied an op locally would diverge from one that never saw it. Every op
//! here moves the document forward.
//!
//! ## A deleted node never comes back
//!
//! A tombstone is permanent (D-035, and the reasoning is in
//! `crates/crdt/src/doc.rs`): once removed, every op on a node is ignored
//! regardless of stamp. Permanence is what makes merge depend only on *whether*
//! a remove exists, which is order-independent.
//!
//! The cost, already recorded when that was decided: **undo cannot resurrect a
//! removed node.** Undoing a delete re-creates the subtree under fresh ids and
//! reports the mapping, so selection and anything else holding an id can follow.
//! Pretending otherwise would mean an undo that looks right and leaves every
//! reference pointing at a tombstone.

use alloc::vec::Vec;

use crdt::{NodeId, Op};

use crate::command::Command;
use crate::selection::Selection;

/// One undoable step.
///
/// Carries the selection as it was *before* the edit, because an undo that
/// restores the shapes and not what was selected makes the user hunt for what
/// they were working on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The command, kept for coalescing and for naming the step in a menu.
    pub command: Command,
    /// What was applied. Replayed as-is on redo.
    pub ops: Vec<Op>,
    /// What undoing this step applies. Built at record time, while the prior
    /// state is still known — recovering it afterwards would mean asking the
    /// document what it used to be, and it does not keep that.
    pub inverse: Vec<Op>,
    /// Selection before the edit.
    pub selection: Selection,
    /// Nodes this step re-creates under new ids when undone.
    pub remap: Vec<(NodeId, NodeId)>,
}

/// The undo and redo stacks.
#[derive(Debug, Clone, Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

/// How many steps are kept.
///
/// A bound rather than a guess: every entry holds its own ops and its inverse,
/// so an unbounded stack grows with the session and the oldest steps are the
/// ones nobody reaches for.
pub const MAX_ENTRIES: usize = 500;

impl History {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Record an edit this actor just made.
    ///
    /// **Clears redo.** Branching history is a different product — once you edit
    /// after undoing, the forward path is gone, which is what every editor does
    /// and what every user expects.
    pub fn record(&mut self, entry: Entry) {
        self.redo.clear();
        self.undo.push(entry);
        if self.undo.len() > MAX_ENTRIES {
            self.undo.remove(0);
        }
    }

    /// Fold an edit into the previous step instead of pushing a new one.
    ///
    /// The ops accumulate and the inverse does **not**: undoing a run of typing
    /// has to land on the value from before the run started, so the earliest
    /// inverse is the one that matters and the later ones would overshoot into
    /// the middle of the gesture.
    pub fn coalesce_into_last(&mut self, mut entry: Entry) -> bool {
        let Some(last) = self.undo.last_mut() else {
            return false;
        };
        if !crate::command::coalesces(&last.command, &entry.command) {
            return false;
        }
        last.ops.append(&mut entry.ops);
        last.command = entry.command;
        self.redo.clear();
        true
    }

    /// The step undo would reverse.
    #[must_use]
    pub fn peek_undo(&self) -> Option<&Entry> {
        self.undo.last()
    }

    /// The step redo would replay.
    #[must_use]
    pub fn peek_redo(&self) -> Option<&Entry> {
        self.redo.last()
    }

    /// Take the next step to undo. The caller applies its inverse and then calls
    /// [`History::pushed_redo`] with what it actually applied.
    pub fn pop_undo(&mut self) -> Option<Entry> {
        self.undo.pop()
    }

    pub fn pushed_redo(&mut self, entry: Entry) {
        self.redo.push(entry);
    }

    pub fn pop_redo(&mut self) -> Option<Entry> {
        self.redo.pop()
    }

    pub fn pushed_undo(&mut self, entry: Entry) {
        self.undo.push(entry);
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    #[must_use]
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    #[must_use]
    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    /// Forget everything. Used when a document is closed or replaced.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// Rewrite every stored id through a mapping.
    ///
    /// **Every entry, both stacks.** When undo re-creates a node under a fresh
    /// id, the entries *around* it still name the dead one — and a later redo
    /// would then insert a child under a tombstone and silently flatten the
    /// tree. A property test found this on `[Insert, Insert]`: insert a node,
    /// insert a child, undo twice, redo twice, and the child came back as a
    /// sibling.
    ///
    /// The mapping has to reach the whole of history because an id minted by
    /// one step is referenced as a *parent* by later steps and as a *child* by
    /// earlier ones.
    pub fn remap_all(&mut self, mapping: &[(NodeId, NodeId)], rewrite: impl Fn(&[Op]) -> Vec<Op>) {
        if mapping.is_empty() {
            return;
        }
        for entry in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            entry.ops = rewrite(&entry.ops);
            entry.inverse = rewrite(&entry.inverse);
            entry.selection.remap(mapping);
            for (_, new) in &mut entry.remap {
                if let Some((_, newer)) = mapping.iter().find(|(old, _)| old == new) {
                    *new = *newer;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec;
    use crdt::Stamp;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn set(node: NodeId, key: &str, value: &str) -> Command {
        Command::Set {
            node,
            key: String::from(key),
            value: String::from(value),
        }
    }

    fn entry(command: Command) -> Entry {
        Entry {
            ops: vec![Op::SetProperty {
                node: 1,
                key: String::from("k"),
                value: String::from("v"),
                stamp: Stamp::new(1, 1),
            }],
            inverse: Vec::new(),
            selection: Selection::new(),
            remap: Vec::new(),
            command,
        }
    }

    #[test]
    fn recording_clears_the_redo_path() {
        let mut history = History::new();
        history.record(entry(set(1, "k", "a")));
        let undone = history.pop_undo().expect("one step");
        history.pushed_redo(undone);
        assert!(history.can_redo());

        // Editing after an undo discards the forward path, as every editor does.
        history.record(entry(set(1, "k", "b")));
        assert!(!history.can_redo(), "redo survived a new edit");
    }

    #[test]
    fn typing_coalesces_into_one_step() {
        let mut history = History::new();
        history.record(entry(set(1, "prop:name", "H")));
        assert!(history.coalesce_into_last(entry(set(1, "prop:name", "He"))));
        assert!(history.coalesce_into_last(entry(set(1, "prop:name", "Hea"))));
        assert_eq!(history.undo_depth(), 1, "three keystrokes, one step");
        assert_eq!(history.peek_undo().unwrap().ops.len(), 3, "ops accumulate");
    }

    #[test]
    fn coalescing_keeps_the_earliest_inverse() {
        // Undoing a run of typing must land before the run started. Replacing
        // the inverse each time would undo to the middle of the gesture.
        let mut first = entry(set(1, "prop:name", "H"));
        first.inverse = vec![Op::SetProperty {
            node: 1,
            key: String::from("prop:name"),
            value: String::from("original"),
            stamp: Stamp::new(1, 1),
        }];
        let mut history = History::new();
        history.record(first);

        let mut later = entry(set(1, "prop:name", "He"));
        later.inverse = vec![Op::SetProperty {
            node: 1,
            key: String::from("prop:name"),
            value: String::from("H"),
            stamp: Stamp::new(2, 1),
        }];
        assert!(history.coalesce_into_last(later));

        let kept = history.peek_undo().expect("the merged step");
        let Op::SetProperty { value, .. } = &kept.inverse[0] else {
            panic!("an inverse set")
        };
        assert_eq!(value, "original", "the inverse must reach before the run");
    }

    #[test]
    fn a_different_gesture_does_not_coalesce() {
        let mut history = History::new();
        history.record(entry(set(1, "prop:name", "H")));
        assert!(!history.coalesce_into_last(entry(set(1, "class", "flex"))));
        assert_eq!(history.undo_depth(), 1, "the refusal must not push");
    }

    #[test]
    fn coalescing_into_an_empty_history_refuses() {
        let mut history = History::new();
        assert!(!history.coalesce_into_last(entry(set(1, "k", "v"))));
        assert_eq!(history.undo_depth(), 0);
    }

    #[test]
    fn the_stack_is_bounded() {
        let mut history = History::new();
        for i in 0..(MAX_ENTRIES + 25) {
            history.record(entry(set(i as NodeId, "k", "v")));
        }
        assert_eq!(history.undo_depth(), MAX_ENTRIES, "unbounded growth");
    }
}
