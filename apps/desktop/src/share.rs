//! D-51 — the share modal: a public link, minted once and copied.
//!
//! The backend has existed since 0033: `POST /files/:id/share` mints the
//! token (returned exactly once, D-058) and `view.` renders the page. This
//! file is the desktop's half: open, mint off the UI thread, show, copy.

use crate::{State, spawn};

impl State {
    /// Open the modal. Minting waits for the button: a person who opened
    /// this to check who has access must not create a link by looking.
    pub(crate) fn open_share(&mut self) {
        if self.file.is_some() {
            self.share_open = true;
            self.edits += 1;
        }
    }

    pub(crate) fn close_share(&mut self) {
        self.share_open = false;
        self.edits += 1;
    }

    /// Mint the public link, off the UI thread like every other api call.
    pub(crate) fn create_share_link(&mut self) {
        let Some(api) = self.api.clone() else {
            return;
        };
        let Some(file) = self.file.as_ref() else {
            return;
        };
        if self.share_rx.is_some() || self.share_link.is_some() {
            // One link per session: minting again would quietly stack
            // credentials nobody can see or revoke from here yet.
            return;
        }
        let id = file.id.clone();
        self.share_rx = Some(spawn(self.waker.clone(), move || api.share_file(&id)));
        self.edits += 1;
    }

    /// Collect the minted link, if the thread has answered. Frame-loop seam.
    pub(crate) fn poll_share(&mut self) -> bool {
        let Some(rx) = self.share_rx.as_ref() else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(url)) => {
                self.share_link = Some(url);
                self.share_rx = None;
                true
            }
            Ok(Err(e)) => {
                self.share_rx = None;
                self.toast(
                    crate::toast::Tone::Reject,
                    "Couldn't create the link",
                    e.to_string(),
                );
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.share_rx = None;
                self.toast(
                    crate::toast::Tone::Reject,
                    "Couldn't create the link",
                    "That stopped unexpectedly.",
                );
                true
            }
        }
    }
}
