//! A host whose document is a replayed op log, staging what it changes.
//!
//! **This is the Durable Object's host.** `apps/api` loads the document's op
//! log from DO storage, replays it here, runs a tool, and persists whatever
//! [`LogHost::take_pending`] hands back. The I/O is the app's; the behaviour
//! is this, and that is the point — it means the suite in `tests/surface.rs`
//! runs against the *actual* remote host rather than a stand-in that happens
//! to resemble it.
//!
//! Staging rather than applying-and-persisting is what makes a dry run safe
//! on a shared document: a preview produces no pending ops, so there is
//! nothing to write and nothing to broadcast to other editors.

use crate::{Host, HostError};
use crdt::{Actor, Document, Lamport, Op};

/// A document materialised from a log, with the ops a call produced.
#[derive(Debug)]
pub struct LogHost {
    document: Document,
    actor: Actor,
    lamport: Lamport,
    pending: Vec<Op>,
    theme: Option<doc::Theme>,
}

impl LogHost {
    /// Replay a log into a host for one connection.
    ///
    /// The Lamport clock starts above everything in the log, so a new
    /// connection's first write orders after every write it has seen. Starting
    /// at zero would make the first edit lose every tie-break against history.
    #[must_use]
    pub fn replay(log: &[Op], actor: Actor) -> Self {
        let mut document = Document::new();
        let mut lamport = 0;
        for op in log {
            document.apply(op);
            lamport = lamport.max(op.stamp().lamport);
        }
        Self {
            document,
            actor,
            lamport,
            pending: Vec::new(),
            theme: None,
        }
    }

    #[must_use]
    pub fn with_theme(mut self, css: &str) -> Self {
        self.theme = Some(doc::Theme::parse(css));
        self
    }

    /// The ops this call produced, for the caller to persist and broadcast.
    ///
    /// Taking rather than borrowing: a caller that persisted the same ops
    /// twice would double every edit, and the type should not let that be an
    /// easy mistake.
    pub fn take_pending(&mut self) -> Vec<Op> {
        core::mem::take(&mut self.pending)
    }

    /// Whether anything is waiting to be written.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        !self.pending.is_empty()
    }
}

impl Host for LogHost {
    fn document(&self) -> &Document {
        &self.document
    }

    fn apply(&mut self, ops: &[Op]) -> Result<(), HostError> {
        // Applied locally *and* staged: the tool's own reads after a write
        // must see it, and the caller still has to persist it.
        for op in ops {
            self.document.apply(op);
            self.pending.push(op.clone());
        }
        Ok(())
    }

    fn actor(&self) -> Actor {
        self.actor
    }

    fn next_lamport(&mut self) -> Lamport {
        self.lamport += 1;
        self.lamport
    }

    fn theme(&self) -> Option<&doc::Theme> {
        self.theme.as_ref()
    }
}

/// So a suite can hold two different hosts in one collection and run the same
/// assertions against both. Without it, "run twice" needs either a macro or a
/// second copy of every test, and a second copy is what drifts.
impl Host for Box<dyn Host> {
    fn document(&self) -> &Document {
        (**self).document()
    }

    fn apply(&mut self, ops: &[Op]) -> Result<(), HostError> {
        (**self).apply(ops)
    }

    fn actor(&self) -> Actor {
        (**self).actor()
    }

    fn next_lamport(&mut self) -> Lamport {
        (**self).next_lamport()
    }

    fn theme(&self) -> Option<&doc::Theme> {
        (**self).theme()
    }

    fn fetch_figma(
        &mut self,
        file_key: &str,
        convert_auto_layout: bool,
    ) -> Result<import::figma::Prepared, crate::ToolError> {
        (**self).fetch_figma(file_key, convert_auto_layout)
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::LogHost;
    use crate::Host;
    use crdt::{Op, Stamp};

    fn set(node: u64, key: &str, value: &str, lamport: u64, actor: u32) -> Op {
        Op::SetProperty {
            node,
            key: key.to_owned(),
            value: value.to_owned(),
            stamp: Stamp::new(lamport, actor),
        }
    }

    #[test]
    fn a_replayed_log_is_the_document_it_describes() {
        let log = vec![set(1, "fill", "#111", 1, 1), set(1, "fill", "#f00", 2, 1)];
        let host = LogHost::replay(&log, 7);
        assert_eq!(host.document().get(1, "fill"), Some("#f00"));
    }

    #[test]
    fn the_clock_starts_above_everything_already_written() {
        let log = vec![set(1, "fill", "#111", 40, 1)];
        let mut host = LogHost::replay(&log, 7);
        // Starting at zero would make this connection's first edit lose every
        // tie-break against history it has already seen.
        assert!(host.next_lamport() > 40);
    }

    #[test]
    fn writes_are_staged_and_taken_once() {
        let mut host = LogHost::replay(&[], 7);
        host.apply(&[set(1, "fill", "#f00", 1, 7)])
            .expect("applies");

        assert!(host.is_dirty());
        // A read after a write must see it, or a tool cannot check its own work.
        assert_eq!(host.document().get(1, "fill"), Some("#f00"));

        let taken = host.take_pending();
        assert_eq!(taken.len(), 1);
        // Persisting the same ops twice would double every edit.
        assert!(host.take_pending().is_empty());
        assert!(!host.is_dirty());
    }

    #[test]
    fn a_host_that_was_only_read_has_nothing_to_persist() {
        let log = vec![set(1, "fill", "#111", 1, 1)];
        let host = LogHost::replay(&log, 7);
        // The property a dry run depends on: nothing to write, nothing to
        // broadcast to other editors.
        assert!(!host.is_dirty());
    }

    #[test]
    fn the_actor_is_the_connection_s_and_does_not_come_from_the_log() {
        let log = vec![set(1, "fill", "#111", 1, 99)];
        let mut host = LogHost::replay(&log, 7);
        assert_eq!(host.actor(), 7);
        let (lamport, actor) = (host.next_lamport(), host.actor());
        host.apply(&[set(2, "fill", "#0f0", lamport, actor)])
            .expect("applies");
        assert!(host.take_pending().iter().all(|op| op.stamp().actor == 7));
    }
}
