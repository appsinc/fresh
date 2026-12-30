//! D-59 — toasts: the event the status strip cannot shout.
//!
//! The strip reports *state*; a toast reports an *event* — an export that
//! landed, a copy that filled the clipboard, a save that did not stick. The
//! artboard's three tones are the whole vocabulary, and every toast expires
//! on its own: a notification that needs dismissing is a chore dressed as
//! information.

use crate::State;

/// How long a toast stays, in seconds of the frame clock.
pub(crate) const SHOWN_FOR: f64 = 6.0;

/// The artboard's three tones, plus caution for the offline edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    /// Something landed: an export written, a file saved.
    Accept,
    /// Something neutral happened: a copy, a mode change.
    Accent,
    /// The connection wobbled; nothing is lost.
    Caution,
    /// Something failed and the person should know now.
    Reject,
}

#[derive(Debug, Clone)]
pub(crate) struct Toast {
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) tone: Tone,
    pub(crate) at: f64,
}

impl State {
    /// Raise one toast.
    pub(crate) fn toast(&mut self, tone: Tone, title: impl Into<String>, body: impl Into<String>) {
        self.toasts.push(Toast {
            title: title.into(),
            body: body.into(),
            tone,
            at: self.clock,
        });
        // Three on screen is the artboard's cap; the oldest yields. More
        // than that is a log, and a log belongs somewhere readable.
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
        self.edits += 1;
    }

    /// Expire what has been seen. Returns whether anything is still up, so
    /// the frame loop keeps drawing while a toast counts down.
    pub(crate) fn tick_toasts(&mut self, now: f64) -> (bool, bool) {
        let before = self.toasts.len();
        self.toasts.retain(|toast| now - toast.at < SHOWN_FOR);
        (self.toasts.len() != before, !self.toasts.is_empty())
    }

    /// The selection's source onto the system clipboard, with the toast the
    /// artboard gives it. One seam for the three surfaces that offer it —
    /// the inspector button, the palette and the context menu.
    pub(crate) fn copy_jsx(&mut self, tx: &mut rune::Tx) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let source = client::component::jsx_of(&self.doc.editor, node);
        let lines = source.lines().count();
        tx.copy(source);
        self.copied = Some(("jsx".to_owned(), self.clock));
        self.toast(
            Tone::Accent,
            "Copied as JSX",
            format!(
                "{lines} line{} on the clipboard",
                if lines == 1 { "" } else { "s" }
            ),
        );
    }
}
