//! A [`Host`](crate::Host) backed by an in-memory document.
//!
//! This is `apps/desktop`'s host in everything but name: the local transport
//! serves the running app's in-memory document, and that is what this is.
//! It lives in the crate rather than in the app so the suite can run against
//! it without starting a desktop app — and so the *same* suite can later be
//! pointed at the Durable Object's host and prove D-020 rather than assert it.

use crate::{Host, HostError};
use crdt::{Actor, Document, Lamport, Op};

/// An in-memory document with a connection's actor and clock.
#[derive(Debug)]
pub struct MemoryHost {
    document: Document,
    actor: Actor,
    lamport: Lamport,
    theme: Option<doc::Theme>,
    /// Every op this host has accepted, so a test can assert that a tool
    /// lowered to the ops it claimed to.
    pub applied: Vec<Op>,
    /// When set, `apply` refuses — for testing what a tool does when storage
    /// says no, which is a path no happy-path test reaches.
    pub refuse: Option<String>,
}

impl MemoryHost {
    #[must_use]
    pub fn new(actor: Actor) -> Self {
        Self {
            document: Document::new(),
            actor,
            lamport: 0,
            theme: None,
            applied: Vec::new(),
            refuse: None,
        }
    }

    #[must_use]
    pub fn with_theme(mut self, css: &str) -> Self {
        self.theme = Some(doc::Theme::parse(css));
        self
    }

    /// Seed state directly, bypassing the tools, so a test can arrange a
    /// document without asserting the tools work first.
    pub fn seed(&mut self, ops: &[Op]) {
        for op in ops {
            self.document.apply(op);
            self.lamport = self.lamport.max(op.stamp().lamport);
        }
    }
}

impl Host for MemoryHost {
    fn document(&self) -> &Document {
        &self.document
    }

    fn apply(&mut self, ops: &[Op]) -> Result<(), HostError> {
        if let Some(message) = &self.refuse {
            return Err(HostError {
                message: message.clone(),
            });
        }
        for op in ops {
            self.document.apply(op);
            self.applied.push(op.clone());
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
