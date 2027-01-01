//! Pasting SVG source onto the canvas (0045).
//!
//! `⌘V` has two meanings and one key: the editor's own clipboard of copied
//! subtrees, and the system clipboard, where an icon copied out of a code
//! editor or a design tool arrives as raw `<svg>` markup. The split lives
//! here: a paste first *requests* (a flag a chord handler can set without a
//! `Tx`), then [`State::flush_paste`] reads the system clipboard on the one
//! seam that has a runtime, and the callback decides: SVG text becomes an
//! svg node through `doc::jsx::svg`, anything else falls through to the
//! internal paste exactly as before.
//!
//! The two-step shape is the same reason `input::chords` exists without a
//! `Tx`: a `Tx` needs a live runtime, so everything up to the clipboard
//! read stays drivable from a test, and the read itself is the one step
//! only a real window exercises.

use rune::Tx;

use crate::State;

impl State {
    /// Mark that the next flush should paste. Set by the `⌘V` chord and the
    /// context menu; carried out by [`State::flush_paste`].
    pub(crate) fn request_paste(&mut self) {
        self.paste_wanted = true;
    }

    /// Carry out a requested paste: read the system clipboard, and route by
    /// what it holds. Called wherever a `Tx` exists right after a handler
    /// that may have requested.
    pub(crate) fn flush_paste(&mut self, tx: &mut Tx) {
        if !core::mem::take(&mut self.paste_wanted) {
            return;
        }
        // One resolver for the whole clipboard: an OS image places as an
        // image fill, svg markup becomes an svg node, and anything else is
        // the editor's own layer clipboard, exactly as paste always behaved.
        tx.read_clipboard(|s: &mut State, content, _tx| {
            if let Some(image) = content.image() {
                s.insert_image_bytes(image.png().to_vec(), "image/png");
            } else if let Some(svg) = doc::jsx::svg::read(content.text()) {
                s.insert_svg(&svg);
            } else {
                s.paste();
            }
        });
    }

    /// Create an svg node from read markup, where a paste lands.
    ///
    /// Sized from `rune_svg::preflight_svg_dimensions / 2` (the preflight
    /// reports the double-density raster size, and the node's box is in CSS
    /// pixels), with the source's own `width`/`height`/`viewBox` as the
    /// fallback and 24 as the last resort, an icon's conventional box.
    pub(crate) fn insert_svg(&mut self, svg: &doc::jsx::svg::Svg) {
        let mut props = svg.props();
        let (w, h) = measure(svg);
        props.push((client::tree::NAME.to_string(), "Vector".to_owned()));
        props.push((
            client::layout::CLASS.to_string(),
            format!("w-[{}px] h-[{}px]", w.round() as i64, h.round() as i64),
        ));

        // Into the selected frame, beside anything else: the same rule the
        // internal paste follows, so the two cannot mean different things.
        let parent = self
            .doc
            .editor
            .selection()
            .key()
            .and_then(|node| {
                if self.can_hold_children(node) {
                    Some(node)
                } else {
                    self.parent_of(node)
                }
            })
            .or_else(|| self.active_page())
            .unwrap_or(client::ROOT);

        if let Ok(applied) = self.doc.run(client::Command::Insert {
            parent,
            place: client::Place::Last,
            props,
        }) {
            if let Some(node) = applied.ops.iter().find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            }) {
                self.doc.editor.selection_mut().select(node);
                self.field = 0;
            }
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }
}

/// The node's box in CSS pixels: the preflight's double-density answer
/// halved, then the markup's own say-so, then 24.
fn measure(svg: &doc::jsx::svg::Svg) -> (f32, f32) {
    let assembled = doc::jsx::svg::assemble(&svg.props(), None, None);
    if let Some(source) = assembled
        && let Ok((w, h)) =
            rune_svg::preflight_svg_dimensions(source.as_bytes(), &rune_svg::SvgOptions::default())
        && w > 0
        && h > 0
    {
        #[allow(clippy::cast_precision_loss)]
        return ((w as f32 / 2.0).max(1.0), (h as f32 / 2.0).max(1.0));
    }
    svg.intrinsic_size().unwrap_or((24.0, 24.0))
}

#[cfg(test)]
mod tests {
    const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"##;

    /// A pasted SVG becomes an svg node: the tag, the verbatim markup, the
    /// root attributes as props, and a box sized from the preflight at half
    /// its double-density answer.
    #[test]
    fn pasting_svg_source_creates_a_sized_svg_node() {
        let mut s = crate::live::fixture::empty_file();
        s.insert_frame(200.0, 100.0);

        let svg = doc::jsx::svg::read(ICON).expect("the icon reads");
        s.insert_svg(&svg);

        let node = s.doc.editor.selection().key().expect("selected");
        let doc = s.doc.editor.document();
        assert_eq!(doc.get(node, "tag"), Some("svg"));
        assert_eq!(
            doc.get(node, "svg"),
            Some(r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#),
        );
        assert_eq!(doc.get(node, "prop:stroke"), Some("\"currentColor\""));
        assert_eq!(
            doc.get(node, "class"),
            Some("w-[24px] h-[24px]"),
            "preflight reports 48x48 at double density; the box is 24",
        );

        // Inside the selected frame, the rule paste follows.
        let frame = s.parent_of(node).expect("a parent");
        assert_eq!(doc.get(frame, "prop:name"), Some("Frame"));
        assert_eq!(doc.get(node, "prop:name"), Some("Vector"));
    }

    /// The box falls back to the viewBox when width and height are absent.
    #[test]
    fn a_view_box_sizes_the_node_when_nothing_else_does() {
        let mut s = crate::live::fixture::empty_file();
        s.insert_frame(200.0, 100.0);
        let svg = doc::jsx::svg::read(r#"<svg viewBox="0 0 32 16"><path d="M0 0h32"/></svg>"#)
            .expect("reads");
        s.insert_svg(&svg);
        let node = s.doc.editor.selection().key().expect("selected");
        assert_eq!(
            s.doc.editor.document().get(node, "class"),
            Some("w-[32px] h-[16px]"),
        );
    }

    /// `⌘V` requests; the flush owns the clipboard. The chord handler has no
    /// `Tx` (that is `input::chords`' documented shape), so the request is
    /// the half a test can drive; the read itself only runs in a window.
    #[test]
    fn the_paste_chord_requests_a_clipboard_read() {
        let mut s = crate::live::fixture::empty_file();
        assert!(!s.paste_wanted);
        crate::input::run_edit(&mut s, crate::keys::Edit::Paste);
        assert!(s.paste_wanted, "the chord leaves a request to flush");
    }

    /// The serialised file carries the pasted markup byte for byte: what
    /// `get_jsx`, Copy as JSX and a commit would all write.
    #[test]
    fn the_pasted_node_serialises_with_its_markup() {
        let mut s = crate::live::fixture::empty_file();
        s.insert_frame(200.0, 100.0);
        let svg = doc::jsx::svg::read(ICON).expect("reads");
        s.insert_svg(&svg);
        let node = s.doc.editor.selection().key().expect("selected");
        let source = client::component::jsx_of(&s.doc.editor, node);
        assert!(
            source.contains(r#"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"#),
            "{source}"
        );
        assert!(
            source.contains(r#"className="w-[24px] h-[24px]""#),
            "{source}"
        );
    }
}
