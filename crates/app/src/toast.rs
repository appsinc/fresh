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

/// What a toast's action link does when pressed.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    /// Reveal the folder an export landed in.
    OpenFolder(std::path::PathBuf),
}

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
    /// The artboard's action link: "Open folder" under an export.
    pub(crate) action: Option<(String, Action)>,
}

impl State {
    /// Raise one toast.
    pub(crate) fn toast(&mut self, tone: Tone, title: impl Into<String>, body: impl Into<String>) {
        self.toast_with(tone, title, body, None);
    }

    /// Raise one toast carrying the artboard's action link.
    pub(crate) fn toast_with(
        &mut self,
        tone: Tone,
        title: impl Into<String>,
        body: impl Into<String>,
        action: Option<(String, Action)>,
    ) {
        self.toasts.push(Toast {
            title: title.into(),
            body: body.into(),
            tone,
            at: self.clock,
            action,
        });
        // Three on screen is the artboard's cap; the oldest yields. More
        // than that is a log, and a log belongs somewhere readable.
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
        self.edits += 1;
    }

    /// Put one toast away by hand: the artboard's close glyph.
    pub(crate) fn dismiss_toast(&mut self, index: usize) {
        if index < self.toasts.len() {
            self.toasts.remove(index);
            self.edits += 1;
        }
    }

    /// Run a toast's action link.
    pub(crate) fn run_toast_action(&mut self, action: &Action, tx: &mut rune::Tx) {
        match action {
            Action::OpenFolder(path) => {
                let url = format!("file://{}", path.display()).replace(' ', "%20");
                let _ = tx.open_url_redacted(&url);
            }
        }
    }

    /// Expire what has been seen. Returns whether anything is still up, so
    /// the frame loop keeps drawing while a toast counts down.
    pub(crate) fn tick_toasts(&mut self, now: f64) -> (bool, bool) {
        let before = self.toasts.len();
        self.toasts.retain(|toast| now - toast.at < SHOWN_FOR);
        (self.toasts.len() != before, !self.toasts.is_empty())
    }

    /// The selection's resolved class string onto the clipboard: D-58's
    /// "Copy class string", the serialisation an agent or a teammate can
    /// paste into code.
    pub(crate) fn copy_class_string(&mut self, tx: &mut rune::Tx) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let library = client::component::library(&self.doc.editor);
        let theme = crate::document::theme(&self.doc.editor);
        let class = client::component::classes(&self.doc.editor, node, &library, &theme);
        if class.is_empty() {
            self.toast(
                Tone::Caution,
                "Nothing to copy",
                "This layer has no classes.",
            );
            return;
        }
        tx.copy(class.clone());
        self.copied = Some(("class".to_owned(), self.clock));
        self.toast(
            Tone::Accent,
            "Copied class string",
            class.chars().take(60).collect::<String>(),
        );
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
