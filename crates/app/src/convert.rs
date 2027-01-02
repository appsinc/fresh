//! Add auto layout (0047, D-102): preview, confirm, one undo step.
//!
//! The chord and the context menu both land in [`State::begin_auto_layout`],
//! which plans the conversion and shows it rather than doing it: the canvas
//! draws the post-solve boxes as ghost outlines while a pinned strip offers
//! Apply and Cancel (Return and Escape say the same). Apply runs the one
//! [`client::Command::Restructure`] the plan lowered to, so the wrappers,
//! the moves and the class writes undo whole; Cancel leaves no trace, since
//! nothing was applied to leave one.
//!
//! The strip is a small pinned bar in the product's own idiom (the follow
//! pill's shape). No artboard draws this surface yet: **flagged for a Paper
//! pass**, see the todo.

use rune::El;
use ui::tokens::Palette;

use crate::State;

/// A planned conversion, waiting on Apply or Cancel.
pub(crate) struct Pending {
    /// The frame being converted, selected again after Apply.
    pub(crate) frame: crdt::NodeId,
    /// The one command Apply runs.
    pub(crate) command: client::Command,
    /// Predicted post-solve boxes, page space, for the ghost outlines.
    pub(crate) ghosts: Vec<[f32; 4]>,
    /// What the strip says: direction, gap, fidelity.
    pub(crate) summary: String,
}

impl State {
    /// Plan the conversion of the selected frame and enter the preview.
    ///
    /// A refusal is a toast carrying the engine's own sentence, drift number
    /// included, because "nothing happened" teaches nobody anything.
    pub(crate) fn begin_auto_layout(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(page) = self.active_page() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let rects = crate::document_scene::rects(&self.doc.editor, page, self.active());
        let Some(item) = client::autolayout::item(&self.doc.editor, node, &rects, &theme) else {
            return;
        };
        match doc::autolayout::plan(&item, &theme) {
            Ok(plan) => {
                let command = client::autolayout::command(&self.doc.editor, &plan, &theme);
                self.convert = Some(Pending {
                    frame: node,
                    command,
                    ghosts: plan.ghosts.clone(),
                    summary: summary(&plan, &theme),
                });
            }
            Err(refusal) => {
                self.convert = None;
                self.toast(
                    crate::toast::Tone::Reject,
                    "Can\u{2019}t add auto layout",
                    refusal.to_string(),
                );
            }
        }
        self.edits += 1;
    }

    /// Apply the pending conversion: one command, one undo step.
    pub(crate) fn apply_auto_layout(&mut self) {
        let Some(pending) = self.convert.take() else {
            return;
        };
        match self.doc.run(pending.command) {
            Ok(applied) => {
                self.agent.record(&applied.ops);
                self.doc.editor.selection_mut().select(pending.frame);
                self.field = 0;
            }
            Err(refusal) => {
                self.toast(
                    crate::toast::Tone::Reject,
                    "Couldn\u{2019}t apply auto layout",
                    format!("{refusal}. Run Add auto layout again to refresh the preview."),
                );
            }
        }
        self.edits += 1;
    }

    /// Put the preview away. Nothing was applied, so nothing is undone.
    pub(crate) fn cancel_auto_layout(&mut self) {
        if self.convert.take().is_some() {
            self.edits += 1;
        }
    }
}

/// The strip's sentence: "Row \u{b7} gap 12 \u{b7} exact". Numbers, never
/// utilities: Tailwind does not appear in the editor UI (D-022).
fn summary(plan: &doc::autolayout::Plan, theme: &doc::Theme) -> String {
    let root = &plan.frames[0];
    let direction = if root.utilities.iter().any(|u| u == "flex-col") {
        "Column"
    } else {
        "Row"
    };
    let mut parts = vec![direction.to_owned()];
    if let Some(gap) = root
        .utilities
        .iter()
        .find_map(|u| u.strip_prefix("gap-"))
        .and_then(|value| doc::layout::length(value, theme))
    {
        parts.push(format!("gap {gap}"));
    }
    if !plan.bands.is_empty() {
        parts.push(format!(
            "{} group{}",
            plan.bands.len(),
            if plan.bands.len() == 1 { "" } else { "s" },
        ));
    }
    if plan.drift == 0.0 {
        parts.push("exact".to_owned());
    } else {
        parts.push(format!("within {}px", plan.drift));
    }
    parts.join(" \u{b7} ")
}

/// The confirmation strip, pinned over the canvas while a plan waits.
#[must_use]
pub(crate) fn strip(s: &State, p: Palette) -> Option<El> {
    let pending = s.convert.as_ref()?;
    let c = ui::c;
    let chip = |key: &'static str, word: &'static str, hint: &'static str, accent: bool| {
        rune::row()
            .key(key)
            .role("button")
            .label(word)
            .focusable(true)
            .center_y()
            .gap(ui::tokens::space::S3)
            .h(24.0)
            .px(ui::tokens::space::S4)
            .radius(ui::tokens::radius::PILL)
            .fill(c(if accent { p.accent } else { p.well }))
            .child(
                rune::text(word)
                    .font(ui::control::tab_label_style())
                    .color(c(if accent { p.on_accent } else { p.text })),
            )
            .child(
                rune::text(hint)
                    .font(ui::control::micro_mono_style())
                    .color(c(if accent {
                        ui::control::fade(p.on_accent, 0.6)
                    } else {
                        p.text_faint
                    })),
            )
    };
    let bar = rune::row()
        .key("convert-strip")
        .center_y()
        .gap(ui::tokens::space::S5)
        .h(36.0)
        .px(ui::tokens::space::S5)
        .radius(ui::tokens::radius::CARD)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .shadow(12.0, 24.0, c(p.shadow))
        .child(
            rune::text("Add auto layout")
                .font(ui::control::body_style())
                .color(c(p.text)),
        )
        .child(
            rune::text(pending.summary.clone())
                .font(ui::control::body_style())
                .color(c(p.text_dim)),
        )
        .child(
            chip("convert-apply", "Apply", "return", true).on_press(|st: &mut State| {
                st.apply_auto_layout();
            }),
        )
        .child(
            chip("convert-cancel", "Cancel", "esc", false).on_press(|st: &mut State| {
                st.cancel_auto_layout();
            }),
        );
    Some(
        rune::row()
            .key("convert-wrap")
            .w_full()
            .center()
            .child(bar)
            // Sit cleanly above the bottom status bar and floating toolbar.
            .pin(Some(0.0), None, Some(0.0), Some(120.0)),
    )
}

#[cfg(test)]
#[path = "convert_tests.rs"]
mod convert_tests;
