//! D-51 — the share modal: a public link, minted once and copied.
//!
//! The backend has existed since 0033: `POST /files/:id/share` mints the
//! token (returned exactly once, D-058) and `view.` renders the page. This
//! file is the desktop's half: open, mint off the UI thread, show, copy.
//! D-52's settings (copying, comments, expiry) and the revoke ride the same
//! spawn-and-poll seam.

use crate::State;
use crate::host::http::spawn_async;

/// What a settings call came back with: new values, or the link gone.
pub(crate) enum Patch {
    Settings(bool, bool),
    Revoked,
}

impl State {
    /// Open the modal. Minting waits for the dropdown: a person who opened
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
            // credentials nobody can see here.
            return;
        }
        let id = file.id.clone();
        self.share_rx = Some(spawn_async(self.waker.clone(), async move {
            api.share_file_async(&id).await
        }));
        self.edits += 1;
    }

    /// D-52's access dropdown. "Anyone with the link" mints; "Only invited
    /// people" revokes, and a later re-share mints a fresh token.
    pub(crate) fn set_share_public(&mut self, public: bool) {
        if public {
            self.create_share_link();
            return;
        }
        let Some(api) = self.api.clone() else {
            return;
        };
        let Some(link) = self.share_link.as_ref() else {
            return;
        };
        if self.share_patch_rx.is_some() {
            return;
        }
        let id = link.id.clone();
        self.share_patch_rx = Some(spawn_async(self.waker.clone(), async move {
            api.revoke_share_link_async(&id)
                .await
                .map(|()| Patch::Revoked)
        }));
        self.edits += 1;
    }

    /// Change who may copy from the published page (D-52).
    pub(crate) fn toggle_allow_copy(&mut self) {
        let next = self.share_link.as_ref().map(|l| !l.allow_copy);
        self.patch_share(next, None, None);
    }

    /// Show or hide comments on the published page (D-52).
    pub(crate) fn toggle_show_comments(&mut self) {
        let next = self.share_link.as_ref().map(|l| !l.show_comments);
        self.patch_share(None, next, None);
    }

    /// Set or clear the link's expiry (D-52). `None` clears.
    pub(crate) fn set_share_expiry(&mut self, hours: Option<i64>, label: &'static str) {
        if self.patch_share(None, None, Some(Some(hours))) {
            self.share_expiry = Some(label);
        }
    }

    /// One settings call in flight at a time, whatever it changes.
    /// Says whether it dispatched, so a caller can keep a label honest.
    fn patch_share(
        &mut self,
        allow_copy: Option<bool>,
        show_comments: Option<bool>,
        expires: Option<Option<Option<i64>>>,
    ) -> bool {
        let Some(api) = self.api.clone() else {
            return false;
        };
        let Some(link) = self.share_link.as_ref() else {
            return false;
        };
        if self.share_patch_rx.is_some() {
            return false;
        }
        let id = link.id.clone();
        let expires_hours = expires.flatten();
        self.share_patch_rx = Some(spawn_async(self.waker.clone(), async move {
            api.update_share_link_async(&id, allow_copy, show_comments, expires_hours)
                .await
                .map(|(copy, comments)| Patch::Settings(copy, comments))
        }));
        self.edits += 1;
        true
    }

    /// Collect a settings change, if the thread has answered.
    pub(crate) fn poll_share_patch(&mut self) -> bool {
        let Some(rx) = self.share_patch_rx.as_ref() else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(Patch::Settings(allow_copy, show_comments))) => {
                if let Some(link) = self.share_link.as_mut() {
                    link.allow_copy = allow_copy;
                    link.show_comments = show_comments;
                }
                self.share_patch_rx = None;
                true
            }
            Ok(Ok(Patch::Revoked)) => {
                self.share_link = None;
                self.share_expiry = None;
                self.share_patch_rx = None;
                true
            }
            Ok(Err(e)) => {
                self.share_patch_rx = None;
                self.toast(
                    crate::toast::Tone::Reject,
                    "Couldn't change the link",
                    e.to_string(),
                );
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.share_patch_rx = None;
                true
            }
        }
    }

    /// Collect the minted link, if the thread has answered. Frame-loop seam.
    pub(crate) fn poll_share(&mut self) -> bool {
        let Some(rx) = self.share_rx.as_ref() else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(link)) => {
                self.share_link = Some(link);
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
