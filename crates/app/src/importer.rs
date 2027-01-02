//! The Import flow: Paper JSX exports and Figma REST files become documents
//! here (0047, D-102).
//!
//! The dialog offers both sources under one modal: Paper (paste from the
//! clipboard or pick a file from disk) and Figma (file URL/key with a keychain
//! PAT, fetched on a worker thread in `figma.rs`). Application lands through
//! `client::importing` for Paper and the equivalent command pipeline for
//! Figma, keeping every import undoable, synced, and visible to MCP (D-020).
//!
//! **Where it lands.** Signed in, the import creates a new file named by the
//! export and applies once that file's document opens; the result is a row on
//! the server and content in its room, surviving a restart (D-079). Offline,
//! it lands in the open document as new page(s); the report says so either way.

use ui::tokens::Palette;

use crate::{State, toast};

/// Which tab is active in the Import modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tab {
    #[default]
    Paper,
    Figma,
}

/// An import waiting for its newly created server file to open.
pub(crate) enum Pending {
    Paper(Box<import::paper::Import>),
    Figma {
        prepared: Box<import::figma::Prepared>,
        assets: Vec<import::figma::Asset>,
    },
}

impl State {
    /// Open the Import dialog. The File menu and the dashboard both land here.
    pub(crate) fn open_import(&mut self) {
        self.import_open = true;
        self.import_status = None;
        if self.auth_auto && self.import_tab == Tab::Figma {
            self.refresh_figma_token_status();
        }
        self.edits += 1;
    }

    pub(crate) fn close_import(&mut self) {
        self.import_open = false;
        self.import_paste_wanted = false;
        self.import_pick_wanted = false;
        self.edits += 1;
    }

    pub(crate) fn select_import_tab(&mut self, tab: Tab) {
        self.import_tab = tab;
        self.import_status = None;
        if self.auth_auto && tab == Tab::Figma {
            self.refresh_figma_token_status();
        }
        self.edits += 1;
    }

    /// The dialog's "Paste and import". No `Tx` in an `on_press`, so this
    /// requests and `flush_import` reads the clipboard on the next frame.
    pub(crate) fn request_import_paste(&mut self) {
        self.import_paste_wanted = true;
    }

    /// The dialog's "Choose file". Same shape: the file dialog needs a `Tx`.
    pub(crate) fn request_import_pick(&mut self) {
        self.import_pick_wanted = true;
    }

    /// Carry out whatever the dialog requested. Called from `frame::poll`,
    /// the first seam after a press that has a `Tx`.
    pub(crate) fn flush_import(&mut self, tx: &mut rune::Tx) {
        if core::mem::take(&mut self.import_paste_wanted) {
            tx.read_clipboard(|s: &mut State, content, _tx| {
                let text = content.text();
                if text.trim().is_empty() {
                    s.import_status = Some("The clipboard has no text on it.".to_owned());
                    s.edits += 1;
                } else {
                    s.import_source(text);
                }
            });
        }
        if core::mem::take(&mut self.import_pick_wanted) {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let options = rune::FileDialogOptions::default()
                    .filter("Paper export", &["jsx", "tsx", "js", "css", "txt"])
                    .confirm_label("Import");
                tx.open_file(options, |s: &mut State, picked, _tx| match picked {
                    Ok(Some(path)) => match std::fs::read_to_string(&path) {
                        Ok(text) => s.import_source(&text),
                        Err(e) => {
                            s.import_status = Some(format!("Could not read that file: {e}."));
                            s.edits += 1;
                        }
                    },
                    Ok(None) => {}
                    Err(e) => {
                        s.import_status = Some(format!("Could not open that file: {e}."));
                        s.edits += 1;
                    }
                });
            }
            #[cfg(target_arch = "wasm32")]
            {
                self.import_file_rx = Some(crate::host::fs_io::pick_file(
                    ".jsx,.tsx,.js,.css,.txt",
                    self.waker.clone(),
                ));
            }
        }
    }

    /// Run the importer over pasted or loaded text, then land the result.
    pub(crate) fn import_source(&mut self, source: &str) {
        // Signed in, the import gets a new file, so it is parsed against an
        // empty theme; offline it joins the open document and must merge
        // with the theme that document already has.
        let ours = if self.api.is_some() {
            doc::Theme::default()
        } else {
            client::theme::of(&self.doc.editor)
        };
        let result = match import::paper::import(source, &ours) {
            Ok(result) => result,
            Err(refused) => {
                self.import_status = Some(format!("Could not import: {refused}."));
                self.edits += 1;
                return;
            }
        };

        if self.api.is_some() {
            // A new file, named by the export. The import applies when the
            // file's document opens (`session::open` takes the pending one).
            let id = self.fresh_id(ids::Kind::File);
            let name = result.page.name.clone();
            self.pending_import = Some(Pending::Paper(Box::new(result)));
            let project = self.project.clone();
            self.create_file_with(id, name, project);
            self.close_import();
        } else {
            self.close_import();
            self.apply_import(result);
        }
    }

    /// Apply a pending import after `session::open` prepared the target document.
    pub(crate) fn apply_pending_import(&mut self, pending: Pending) {
        match pending {
            Pending::Paper(result) => self.apply_import(*result),
            Pending::Figma { prepared, assets } => {
                self.apply_figma_import(*prepared, assets);
            }
        }
    }

    /// Land a Paper import in the open document and show its receipts.
    pub(crate) fn apply_import(&mut self, result: import::paper::Import) {
        let name = result.page.name.clone();
        match client::importing::apply(&mut self.doc, &result, &name) {
            Ok(outcome) => {
                // The agent's mirror of the document sees the import the way
                // it sees every other edit.
                self.agent.record(&outcome.ops);
                self.page = Some(outcome.page);
                self.doc.editor.selection_mut().select(outcome.page);
                self.import_report = Some(result.report);
                self.import_report_open = true;
                self.import_detail = false;
                self.live = true;
                self.edits += 1;
            }
            Err(refusal) => {
                self.toast(
                    toast::Tone::Reject,
                    "Import failed",
                    format!("{refusal}. Whatever landed before the failure is still here."),
                );
            }
        }
    }

    pub(crate) fn close_import_report(&mut self) {
        self.import_report_open = false;
        self.edits += 1;
    }

    pub(crate) fn toggle_import_detail(&mut self) {
        self.import_detail = !self.import_detail;
        self.edits += 1;
    }
}

/// The last import's report as the Code tab shows it: the stored document
/// property, which survives a restart, over the session's in-memory copy.
pub(crate) fn stored(s: &State) -> Option<serde_json::Value> {
    client::importing::stored_report(&s.doc.editor)
}

/// One line of report detail: `item · what happened`.
pub(crate) fn detail_line(entry: &serde_json::Value) -> String {
    let item = entry["item"].as_str().unwrap_or("?");
    match entry["disposition"].as_str() {
        Some("normalised") => format!(
            "{item} \u{2192} {}",
            entry["to"].as_str().unwrap_or("its v4 name")
        ),
        Some("inert") => format!("{item} (kept, not applied)"),
        Some("dropped") => format!(
            "{item} (dropped: {})",
            entry["reason"].as_str().unwrap_or("no reason recorded")
        ),
        _ => item.to_owned(),
    }
}

/// The headline's tone: caution the moment anything was dropped.
pub(crate) fn tone(counts: &serde_json::Value, p: Palette) -> rune::Color {
    if counts["dropped"].as_u64().unwrap_or(0) > 0 {
        ui::control::c(p.caution)
    } else {
        ui::control::c(p.accept)
    }
}
