//! The asset upload queue: offline is normal operation (0045).
//!
//! Placing an image writes the bytes to the local cache and the class into
//! the document before any server is reached; the only thing left owing is
//! the upload, and this queue is where it waits. The same shape as the op
//! queue in [`crate::link`]: record locally, drain when the link allows,
//! keep anything that fails for the next attempt.
//!
//! # Why the uploader is injected
//!
//! This crate owns transport and durability, never semantics, and it owns no
//! HTTP client either: the desktop uploads over `ureq` on a worker thread
//! and a browser would use `fetch`. [`AssetQueue::drain`] takes the uploader
//! as an argument, which is a real seam rather than a test-only branch, and
//! is what lets the offline suite drive it the way `Loopback` drives the op
//! queue: with both ends in the process and no socket.

use alloc::string::String;
use alloc::vec::Vec;

/// One upload that has not been confirmed by the server yet.
///
/// Carries the bytes rather than a cache path, so the queue works on a host
/// with no filesystem. The desktop also has the bytes in its cache; holding
/// them here as well costs memory only while the upload is owed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingUpload {
    /// The file the upload authorizes through: `POST /files/<file>/assets`.
    pub file: String,
    /// The content-addressed name (`doc::assets`), for display and dedupe.
    pub name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Why one upload attempt did not settle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadError {
    /// The server was not reachable. The upload stays queued and the drain
    /// stops: the next one will fail the same way, and a queue that hammers
    /// a dead link turns a lid-close into a retry storm.
    Offline,
    /// The server answered and said no. The upload is dropped with its
    /// reason, because retrying a refusal produces the same refusal.
    Refused(String),
}

/// What one drain accomplished.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drained {
    /// Names the server confirmed.
    pub uploaded: Vec<String>,
    /// Names dropped because the server refused them, with the reasons.
    pub refused: Vec<(String, String)>,
}

/// The queue itself. Plain state: the caller decides when to drain.
#[derive(Debug, Default)]
pub struct AssetQueue {
    pending: Vec<PendingUpload>,
}

impl AssetQueue {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            pending: Vec::new(),
        }
    }

    /// Record an upload owed to the server.
    ///
    /// Queueing the same name for the same file twice is collapsed here:
    /// the name is content-addressed, so a second place of the same image
    /// owes the server nothing more than the first did.
    pub fn record(&mut self, upload: PendingUpload) {
        let duplicate = self
            .pending
            .iter()
            .any(|p| p.name == upload.name && p.file == upload.file);
        if !duplicate {
            self.pending.push(upload);
        }
    }

    /// What is still owed, oldest first.
    #[must_use]
    pub fn pending(&self) -> &[PendingUpload] {
        &self.pending
    }

    /// Take everything owed, leaving the queue empty.
    ///
    /// For a host that drains on another thread: the worker takes the
    /// uploads, runs [`AssetQueue::drain`] over its own copy, and records
    /// what did not land back here when it reports in.
    #[must_use]
    pub fn take(&mut self) -> Vec<PendingUpload> {
        core::mem::take(&mut self.pending)
    }

    /// Try to settle the queue through `upload`, oldest first.
    ///
    /// Stops at the first [`UploadError::Offline`], leaving that upload and
    /// everything after it queued: offline is a property of the link, not of
    /// the upload, and the rest would only fail the same way. A refusal
    /// drops its upload and carries on: the server has answered, and the
    /// answer will not change on retry.
    pub fn drain(
        &mut self,
        mut upload: impl FnMut(&PendingUpload) -> Result<(), UploadError>,
    ) -> Drained {
        let mut drained = Drained::default();
        // Always the head: a settled or refused upload is removed, so the
        // next one slides into its place, and an offline link stops the loop.
        while !self.pending.is_empty() {
            match upload(&self.pending[0]) {
                Ok(()) => {
                    let settled = self.pending.remove(0);
                    drained.uploaded.push(settled.name);
                }
                Err(UploadError::Offline) => break,
                Err(UploadError::Refused(reason)) => {
                    let dropped = self.pending.remove(0);
                    drained.refused.push((dropped.name, reason));
                }
            }
        }
        drained
    }
}
