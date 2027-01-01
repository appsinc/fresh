//! D-35: the breakpoint chips as a control.
//!
//! Split from `edit.rs` at the 800-line cap. The seam is real: everything
//! here is about which viewport a frame *is*, where `edit.rs` is about
//! changing what is inside one.

use crate::State;

impl State {
    /// D-35's chips: put the previewed frame at the chip's device width.
    ///
    /// The widths are the drawn design's — `sm · 390`, `md · 768`,
    /// `lg · 1440` — device sizes, not Tailwind's min-widths. Resolution does
    /// not care which chip was pressed: each frame is its own viewport, so
    /// the breakpoint in force follows from the width this writes
    /// (`doc::resolve::Breakpoint::at_width`).
    pub(crate) fn choose_breakpoint(&mut self, index: usize) {
        const WIDTHS: [f32; 3] = [390.0, 768.0, 1440.0];
        let Some(page) = self.active_page() else {
            return;
        };
        // The frame the chips describe: the selection's own top-level frame,
        // or the page's only frame when nothing is selected.
        let frame = self
            .doc
            .editor
            .selection()
            .key()
            .and_then(|node| self.top_frame(page, node))
            .or_else(|| {
                let frames = self.doc.editor.children(page);
                (frames.len() == 1).then(|| frames[0])
            });
        let Some(frame) = frame else {
            return;
        };
        self.doc.editor.selection_mut().select(frame);
        self.resize_selection(Some(WIDTHS[index.min(2)]), None);
    }

    /// The variants in force **where the selection sits** (D-35).
    ///
    /// The canvas already paints each frame at its own breakpoint; a panel
    /// reading the selection with the base `Active` would describe a fill
    /// the canvas is not showing. The solved rect carries the answer.
    #[must_use]
    pub(crate) fn selection_active(&self) -> doc::Active {
        let base = self.active();
        let Some(node) = self.doc.editor.selection().key() else {
            return base;
        };
        let Some(page) = self.active_page() else {
            return base;
        };
        crate::document_scene::rects(&self.doc.editor, page, base)
            .iter()
            .find(|rect| rect.node == node)
            .map_or(base, |rect| rect.active)
    }

    /// The top-level frame holding `node` on `page`, if any.
    fn top_frame(&self, page: crdt::NodeId, node: crdt::NodeId) -> Option<crdt::NodeId> {
        let doc = self.doc.editor.document();
        let mut current = node;
        for _ in 0..=doc.nodes().len() {
            let (parent, _) = doc.placement(current)?;
            if parent == page {
                return Some(current);
            }
            current = parent;
        }
        None
    }
}

/// D-36's switcher pill, or `None` while the page has nothing to preview.
///
/// The chips are the artboard's, plus Pressed: the subset accepts `active:`
/// (`crates/doc`'s interaction set), and D-053 says every class a document
/// can carry needs a control that can reach it — a preview bar missing one
/// state would make that state authorable by an agent and invisible to a
/// person.
pub(crate) fn state_switcher(s: &State, p: ui::tokens::Palette) -> Option<rune::El> {
    use doc::resolve::Preview;
    if s.preview == Preview::Default && !page_has_states(s) {
        return None;
    }
    let chips = [
        Preview::Default,
        Preview::Hover,
        Preview::Focus,
        Preview::Pressed,
        Preview::Disabled,
    ]
    .into_iter()
    .map(|state| {
        ui::chrome::breakpoint_chip(state.label(), state == s.preview, p).on_press(
            move |st: &mut State| {
                st.preview = state;
                st.edits += 1;
            },
        )
    })
    .collect();
    Some(ui::chrome::breakpoint_pill(chips, p).key("state-pill"))
}

/// Whether any class on the page carries an interaction variant.
fn page_has_states(s: &State) -> bool {
    let Some(page) = s.active_page() else {
        return false;
    };
    let doc = s.doc.editor.document();
    let mut stack = vec![page];
    while let Some(node) = stack.pop() {
        if let Some(class) = doc.get(node, client::layout::CLASS)
            && class.split_whitespace().any(|part| {
                // Every segment but the last is a variant; the state can sit
                // behind a breakpoint or the mode (`md:hover:bg-ink`).
                let mut variants: Vec<&str> = part.split(':').collect();
                variants.pop();
                variants.iter().any(|head| {
                    matches!(
                        *head,
                        "hover"
                            | "focus"
                            | "focus-visible"
                            | "focus-within"
                            | "active"
                            | "disabled"
                    )
                })
            })
        {
            return true;
        }
        stack.extend(s.doc.editor.children(node));
    }
    false
}
