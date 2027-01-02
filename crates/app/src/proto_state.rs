//! Prototype mutations, presentation session lifecycle, and the quiet
//! accessibility badge shown in the inspector.
//!
//! Keeps all `client::proto` and `doc::a11y` wiring together in one small
//! module so `inspector_panel.rs`, `proto_panel.rs`, and `live.rs` stay well
//! under the 800-line cap.

use client::Editor;
use client::proto::{FireOutcome, Graph, Session};
use crdt::NodeId;
use doc::proto::{Action, Interaction, Trigger};
use rune::{El, el, row, text};
use ui::c;
use ui::control::label_style;
use ui::tokens::{Palette, radius, space};

use crate::State;

/// Device presets shown in presentation mode chrome.
pub(crate) const DEVICES: [(&str, f32, f32); 3] = [
    ("Desktop", 1440.0, 900.0),
    ("Tablet", 768.0, 1024.0),
    ("Mobile", 390.0, 844.0),
];

impl State {
    /// Every top-level frame `(id, name)` available as a prototype destination.
    #[must_use]
    pub(crate) fn proto_frames(&self) -> Vec<(u64, String)> {
        let graph = Graph::from_document(self.doc.editor.document());
        graph
            .frame_roots()
            .iter()
            .copied()
            .map(|id| {
                let name = self
                    .doc
                    .editor
                    .document()
                    .get(id, client::tree::NAME)
                    .unwrap_or("Frame")
                    .to_owned();
                (id, name)
            })
            .collect()
    }

    /// Resolve a node to its enclosing top-level frame root, if any.
    fn enclosing_frame(&self, node: NodeId) -> Option<NodeId> {
        let graph = Graph::from_document(self.doc.editor.document());
        let roots = graph.frame_roots();
        let mut cursor = Some(node);
        while let Some(id) = cursor {
            if roots.contains(&id) {
                return Some(id);
            }
            cursor = self
                .doc
                .editor
                .document()
                .placement(id)
                .map(|(parent, _)| parent)
                .filter(|parent| *parent != client::ROOT);
        }
        None
    }

    /// Append a default interaction to `node`.
    pub(crate) fn proto_add(&mut self, node: NodeId) {
        let frames = self.proto_frames();
        let own_frame = self.enclosing_frame(node);
        let action = frames
            .iter()
            .find(|(id, _)| Some(*id) != own_frame && *id != node)
            .or_else(|| frames.first())
            .map_or(Action::Back, |(id, _)| Action::Navigate(*id));
        let interaction = Interaction::new(Trigger::Click, action);
        if let Ok(cmd) = client::proto::add_interaction(&self.doc.editor, node, interaction)
            && let Ok(applied) = self.doc.run(cmd)
        {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Remove interaction `index` from `node`.
    pub(crate) fn proto_remove(&mut self, node: NodeId, index: usize) {
        if let Ok(cmd) = client::proto::remove_interaction(&self.doc.editor, node, index)
            && let Ok(applied) = self.doc.run(cmd)
        {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Mutate interaction `index` on `node` and commit through `client::proto::set_interactions`.
    pub(crate) fn proto_mutate(
        &mut self,
        node: NodeId,
        index: usize,
        mutate: impl FnOnce(&mut Interaction, &[(u64, String)]),
    ) {
        let frames = self.proto_frames();
        let mut list = client::proto::interactions_of(&self.doc.editor, node);
        let Some(item) = list.get_mut(index) else {
            return;
        };
        mutate(item, &frames);
        if let Ok(cmd) = client::proto::set_interactions(&self.doc.editor, node, &list)
            && let Ok(applied) = self.doc.run(cmd)
        {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Toggle `prop:fixed` on `node`.
    pub(crate) fn proto_toggle_fixed(&mut self, node: NodeId) {
        let next = !client::proto::is_fixed(&self.doc.editor, node);
        let cmd = client::proto::set_fixed(&self.doc.editor, node, next);
        if let Ok(applied) = self.doc.run(cmd) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Start presentation mode on the selected frame or first frame root.
    pub(crate) fn start_presentation(&mut self) {
        let graph = Graph::from_document(self.doc.editor.document());
        let start = self
            .doc
            .editor
            .selection()
            .key()
            .and_then(|node| self.enclosing_frame(node))
            .or_else(|| graph.frame_roots().first().copied());
        let Some(frame) = start else {
            self.toast(
                crate::toast::Tone::Caution,
                "Nothing to present",
                "Add a frame before starting presentation mode.",
            );
            return;
        };
        let mut session = Session::new(graph);
        if session.start(frame).is_ok() {
            self.proto_session = Some(session);
            self.edits += 1;
        }
    }

    /// Close presentation mode.
    pub(crate) fn exit_presentation(&mut self) {
        if self.proto_session.take().is_some() {
            self.edits += 1;
        }
    }

    /// Restart presentation mode at its initial frame.
    pub(crate) fn restart_presentation(&mut self) {
        let Some(session) = self.proto_session.as_mut() else {
            return;
        };
        let root = session
            .back_stack()
            .first()
            .copied()
            .or_else(|| session.current())
            .or_else(|| session.graph().frame_roots().first().copied());
        if let Some(frame) = root {
            let _ = session.start(frame);
            self.edits += 1;
        }
    }

    /// Pop the top overlay or step back one frame in presentation mode.
    pub(crate) fn back_presentation(&mut self) {
        let Some(session) = self.proto_session.as_mut() else {
            return;
        };
        if !matches!(session.back(), client::proto::FireOutcome::NoMatch) {
            self.edits += 1;
        }
    }

    /// Handle Escape inside presentation mode: close top overlay, else exit.
    pub(crate) fn escape_presentation(&mut self) {
        let Some(session) = self.proto_session.as_mut() else {
            return;
        };
        if session.escape() == FireOutcome::Exit {
            self.proto_session = None;
        }
        self.edits += 1;
    }

    /// Handle an outside click on the top overlay scrim in presentation mode.
    pub(crate) fn outside_click_overlay(&mut self) {
        let Some(session) = self.proto_session.as_mut() else {
            return;
        };
        if session.outside_click().is_some() {
            self.edits += 1;
        }
    }

    /// Fire a click interaction authored on `node` inside presentation mode.
    pub(crate) fn fire_presentation_node(&mut self, node: NodeId) -> Option<FireOutcome> {
        let outcome = {
            let session = self.proto_session.as_mut()?;
            session.fire_on(node, &Trigger::Click).ok()?
        };
        match &outcome {
            FireOutcome::NoMatch => {}
            FireOutcome::Navigated { .. }
            | FireOutcome::OpenedOverlay(_)
            | FireOutcome::ClosedOverlay { .. }
            | FireOutcome::WentBack { .. } => {
                self.edits += 1;
            }
            FireOutcome::OpenUrl(url) => {
                self.proto_last_url = Some(url.clone());
                self.toast(crate::toast::Tone::Accent, "External link", url.clone());
                self.edits += 1;
            }
            FireOutcome::Exit => {
                self.proto_session = None;
                self.edits += 1;
            }
        }
        Some(outcome)
    }

    /// Cycle presentation device preset (`Desktop`, `Tablet`, `Mobile`).
    #[allow(dead_code)]
    pub(crate) fn cycle_proto_device(&mut self) {
        self.proto_device = (self.proto_device + 1) % DEVICES.len();
        self.edits += 1;
    }
}

/// Quiet accessibility warning row shown inside the inspector when the
/// selected node has a WCAG 2.1 AA contrast issue or a `< 44px` hit target.
#[must_use]
pub(crate) fn a11y_badge(editor: &Editor, node: NodeId, p: Palette) -> Option<El> {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let raw_class = client::component::classes(editor, node, &library, &theme);
    let (list, _) = doc::class::parse(&raw_class, &theme);
    let style = doc::a11y::read_style(&list, &theme);

    let mut notes: Vec<String> = Vec::new();
    if let (Some(fg), Some(bg)) = (style.fg.as_deref(), style.bg.as_deref()) {
        let size = style
            .font_size_px
            .unwrap_or(doc::a11y::DEFAULT_FONT_SIZE_PX);
        if let Some(warn) = doc::a11y::check_contrast(node, fg, bg, size, style.bold) {
            notes.push(format!(
                "Contrast {:.1}:1 (needs {:.1}:1)",
                warn.ratio, warn.required
            ));
        }
    }
    let tag = editor.document().get(node, client::tree::TAG);
    let has_interactions = !client::proto::interactions_of(editor, node).is_empty();
    if let (Some(w), Some(h)) = (style.width, style.height)
        && let Some(warn) = doc::a11y::check_hit_target(
            node,
            tag,
            has_interactions,
            w,
            h,
            doc::a11y::MIN_HIT_TARGET_PX,
        )
    {
        notes.push(format!(
            "Target {}x{}px (< {}px)",
            warn.width.round() as i32,
            warn.height.round() as i32,
            warn.min_px.round() as i32
        ));
    }

    if notes.is_empty() {
        return None;
    }

    Some(
        row()
            .key("a11y-badge")
            .w_full()
            .center_y()
            .gap(space::S2)
            .mx(space::S5)
            .px(space::S3)
            .py(space::S2)
            .radius(radius::CONTROL)
            .fill(c(p.well))
            .border(1.0, c(p.line))
            .child(
                el().key("a11y-dot")
                    .size(6.0, 6.0)
                    .radius(radius::PILL)
                    .fill(c(p.caution)),
            )
            .child(
                text(notes.join(" · "))
                    .font(label_style())
                    .color(c(p.text_dim))
                    .grow(1.0)
                    .wrap(),
            ),
    )
}
