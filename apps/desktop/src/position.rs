//! D-29's Position block: where a node sits, and the absolute escape hatch.
//!
//! X and Y are real fields on an absolute node (they write its insets) and
//! honest readouts on a flow child (the laid-out offset, disabled, with the
//! reason). The toggle freezes a node where the flow put it, and turning it
//! off strips the whole position family so the file stays clean.

use crate::State;

/// What the Position fields show for one node.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Info {
    pub(crate) x: String,
    pub(crate) y: String,
    /// Whether typing into X/Y means anything: true only for absolute nodes.
    pub(crate) editable: bool,
    pub(crate) absolute: bool,
    pub(crate) clipped: bool,
}

/// The page a node sits on: the ancestor whose own parent is the root.
fn page_of(editor: &client::Editor, node: crdt::NodeId) -> Option<crdt::NodeId> {
    let mut at = node;
    loop {
        let (parent, _) = editor.document().placement(at)?;
        if parent == client::ROOT {
            return Some(at);
        }
        at = parent;
    }
}

/// Where the layout put a node, relative to its parent: the base a drag or
/// a freeze measures from. Solves the node's page, which the canvas solves
/// every frame anyway.
fn offset_in_parent(editor: &client::Editor, node: crdt::NodeId) -> Option<(f32, f32)> {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let page = page_of(editor, node)?;
    let rects = client::layout::solve_with(
        editor,
        page,
        client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
        doc::Active::light(),
        &library,
        &theme,
    );
    let own = rects.iter().find(|r| r.node == node)?;
    let (parent, _) = editor.document().placement(node)?;
    let parent_rect = rects.iter().find(|r| r.node == parent)?;
    Some((own.x - parent_rect.x, own.y - parent_rect.y))
}

/// The size the layout gave a node, for the size menu's freeze actions:
/// "Fixed" and "Add min width" both start from what is on the canvas now.
pub(crate) fn solved_size(editor: &client::Editor, node: crdt::NodeId) -> Option<(f32, f32)> {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let page = page_of(editor, node)?;
    let rects = client::layout::solve_with(
        editor,
        page,
        client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
        doc::Active::light(),
        &library,
        &theme,
    );
    let own = rects.iter().find(|r| r.node == node)?;
    Some((own.w, own.h))
}

/// Read the block. Solves the node's page when the flow position is needed;
/// the canvas solves the same page every frame, so this is a second read of
/// a warm path, not a new cost class.
pub(crate) fn info(editor: &client::Editor, node: crdt::NodeId) -> Info {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let parent_axis = client::layout::parent_axis(editor, node, &theme);
    let layout = client::layout::layout_of_with(
        editor,
        node,
        parent_axis,
        doc::Active::light(),
        &library,
        &theme,
    );
    let classes = client::component::classes(editor, node, &library, &theme);
    let clipped = classes
        .split_whitespace()
        .any(|token| token == "overflow-hidden");

    if layout.absolute {
        let show = |v: Option<f32>| v.map_or_else(|| "Auto".to_owned(), |px| format!("{px}"));
        return Info {
            x: show(layout.inset[3]),
            y: show(layout.inset[0]),
            editable: true,
            absolute: true,
            clipped,
        };
    }

    // The flow position, relative to the parent: a readout, not a field.
    let position = offset_in_parent(editor, node);
    match position {
        Some((x, y)) => Info {
            x: format!("{}", x.round()),
            y: format!("{}", y.round()),
            editable: false,
            absolute: false,
            clipped,
        },
        None => Info {
            x: crate::document::EMPTY.to_owned(),
            y: crate::document::EMPTY.to_owned(),
            editable: false,
            absolute: false,
            clipped,
        },
    }
}

impl State {
    /// D-29's Absolute position toggle. On freezes the node exactly where
    /// the flow put it; off strips the whole position family, and the node
    /// re-enters flow where its siblings put it.
    pub(crate) fn toggle_absolute(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let layout = client::layout::layout_of_with(
            &self.doc.editor,
            node,
            client::layout::parent_axis(&self.doc.editor, node, &theme),
            doc::Active::light(),
            &library,
            &theme,
        );

        let value = if layout.absolute {
            client::layout::without(
                &self.doc.editor,
                node,
                &[
                    "absolute", "static", "relative", "left-", "right-", "top-", "bottom-",
                    "inset-", "inset-x-", "inset-y-",
                ],
                &theme,
            )
        } else {
            let current = info(&self.doc.editor, node);
            let (Ok(x), Ok(y)) = (current.x.parse::<f32>(), current.y.parse::<f32>()) else {
                return;
            };
            client::layout::rewrite(
                &self.doc.editor,
                node,
                &[
                    "absolute",
                    &doc::layout::spacing_utility("left", x, &theme),
                    &doc::layout::spacing_utility("top", y, &theme),
                ],
                &theme,
            )
        };
        self.set_class(node, value);
    }

    /// Move an absolute node by a drag's travel. Returns false for a flow
    /// child, whose drag is a reorder and belongs to `move_selection_to`.
    ///
    /// **A drag writes insets, never x/y properties**: the same left/top
    /// classes the X and Y fields write, so the gesture and the field are one
    /// edit with two handles on it.
    pub(crate) fn drag_absolute_by(&mut self, node: crdt::NodeId, dx: f32, dy: f32) -> bool {
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let layout = client::layout::layout_of_with(
            &self.doc.editor,
            node,
            client::layout::parent_axis(&self.doc.editor, node, &theme),
            doc::Active::light(),
            &library,
            &theme,
        );
        if !layout.absolute {
            return false;
        }
        if dx == 0.0 && dy == 0.0 {
            // The drag is this node's to consume either way: a zero-travel
            // release must not fall through and become a reorder.
            return true;
        }
        // An explicit inset is the exact base; `Auto` falls back to where the
        // solve put the box, which is what the designer sees.
        let solved = offset_in_parent(&self.doc.editor, node);
        let base_x = layout.inset[3].or(solved.map(|(x, _)| x));
        let base_y = layout.inset[0].or(solved.map(|(_, y)| y));
        let (Some(x), Some(y)) = (base_x, base_y) else {
            return true;
        };
        let value = client::layout::place(
            &self.doc.editor,
            node,
            (x + dx).round(),
            (y + dy).round(),
            &theme,
        );
        self.set_class(node, value);
        true
    }

    /// D-29's Clip content toggle: `overflow-hidden`, or its clean absence.
    pub(crate) fn toggle_clip(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let clipped = info(&self.doc.editor, node).clipped;
        let value = if clipped {
            client::layout::without(&self.doc.editor, node, &["overflow-"], &theme)
        } else {
            client::layout::rewrite(&self.doc.editor, node, &["overflow-hidden"], &theme)
        };
        self.set_class(node, value);
    }

    /// D-29's padding link. Linking with four different sides is a real
    /// edit: the top value wins and the write is one `p-` the merge spreads
    /// to every side, which is also what makes it one undo step.
    pub(crate) fn toggle_padding_link(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let layout = client::layout::layout_of_with(
            &self.doc.editor,
            node,
            client::layout::parent_axis(&self.doc.editor, node, &theme),
            doc::Active::light(),
            &library,
            &theme,
        );
        let [top, right, bottom, left] = layout.padding;
        let uniform = top == right && right == bottom && bottom == left;
        if self.padding_unlinked || !uniform {
            self.padding_unlinked = false;
            if !uniform {
                self.apply_change(client::layout::Change::Padding(top));
            }
        } else {
            self.padding_unlinked = true;
        }
    }

    /// One class write, recorded for the agent like every other edit.
    fn set_class(&mut self, node: crdt::NodeId, value: String) {
        let command = client::Command::Set {
            node,
            key: client::layout::CLASS.into(),
            value,
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
        }
        self.edits += 1;
    }
}

#[cfg(test)]
mod tests {
    /// The round trip D-29's toggle promises: freeze where the flow put it,
    /// release, and nothing about the file remembers the trip.
    #[test]
    fn absolute_freezes_and_releases_cleanly() {
        let mut s = crate::State::default();
        crate::scenes::scene_live(&mut s);
        let page = s.active_page().expect("a page");
        let frame = s.doc.editor.children(page)[0];
        let child = s.doc.editor.children(frame)[0];
        s.doc.editor.selection_mut().select(child);

        let before = super::info(&s.doc.editor, child);
        assert!(!before.editable, "a flow child's X/Y are a readout");

        s.toggle_absolute();
        let frozen = super::info(&s.doc.editor, child);
        assert!(frozen.absolute);
        assert!(frozen.editable);
        assert_eq!(frozen.x, before.x, "frozen exactly where the flow put it");
        assert_eq!(frozen.y, before.y);

        s.toggle_absolute();
        let class = s
            .doc
            .editor
            .document()
            .get(child, client::layout::CLASS)
            .unwrap_or_default();
        assert!(
            !class.contains("absolute") && !class.contains("left-") && !class.contains("top-"),
            "the release leaves no stale position behind: {class}",
        );
    }

    /// Dragging an absolute node moves its insets, not its place in the tree.
    ///
    /// **The gesture and the X/Y fields are one edit.** Before this, a drag on an
    /// absolutely positioned node fell into the reorder path, so the node snapped
    /// back to wherever its left/top classes said, and the drag read as broken.
    #[test]
    fn dragging_an_absolute_node_writes_its_insets() {
        let mut s = crate::State::default();
        crate::scenes::scene_live(&mut s);
        s.view.zoom = 1.0;
        s.view.pan = [0.0, 0.0];
        let page = s.active_page().expect("a page");
        let frame = s.doc.editor.children(page)[0];
        // The last child: an absolute node is hit in document order, so an
        // earlier sibling frozen in place would sit under the reflowed ones.
        let child = *s.doc.editor.children(frame).last().expect("children");
        s.doc.editor.selection_mut().select(child);
        s.toggle_absolute();

        let before = s
            .doc
            .editor
            .document()
            .get(child, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned();
        let frozen = crate::position::info(&s.doc.editor, child);
        let (bx, by): (f32, f32) = (
            frozen.x.parse().expect("a frozen left"),
            frozen.y.parse().expect("a frozen top"),
        );
        let rect = s.selection_rect().expect("a selection");
        s.begin_drag(rect.0 + rect.2 / 2.0, rect.1 + rect.3 / 2.0);
        assert_eq!(
            s.drag,
            Some(crate::edit::Drag::Move {
                node: child,
                at: s.to_canvas(rect.0 + rect.2 / 2.0, rect.1 + rect.3 / 2.0),
            }),
            "the press lands on the node under test",
        );
        s.drag_by(40.0, 25.0);
        s.end_drag();

        let class = s
            .doc
            .editor
            .document()
            .get(child, client::layout::CLASS)
            .unwrap_or_default();
        assert_ne!(class, before, "the drag wrote something");
        assert!(
            class.contains("absolute"),
            "still absolute after the drag: {class}",
        );
        let parent = s.parent_of(child).expect("a parent");
        assert_eq!(parent, frame, "an absolute drag never reparents");
        let moved = crate::position::info(&s.doc.editor, child);
        let x: f32 = moved.x.parse().expect("a number");
        let y: f32 = moved.y.parse().expect("a number");
        // The travel was 40,25 in slot points at zoom 1: the insets follow it.
        assert!(
            (x - bx - 40.0).abs() <= 1.0,
            "left moved by the travel: {x}"
        );
        assert!((y - by - 25.0).abs() <= 1.0, "top moved by the travel: {y}");
    }

    /// Clip is a toggle over one class, and off means absent.
    #[test]
    fn clip_content_toggles_cleanly() {
        let mut s = crate::State::default();
        crate::scenes::scene_live(&mut s);
        let page = s.active_page().expect("a page");
        let frame = s.doc.editor.children(page)[0];
        s.doc.editor.selection_mut().select(frame);

        assert!(!super::info(&s.doc.editor, frame).clipped);
        s.toggle_clip();
        assert!(super::info(&s.doc.editor, frame).clipped);
        s.toggle_clip();
        let class = s
            .doc
            .editor
            .document()
            .get(frame, client::layout::CLASS)
            .unwrap_or_default();
        assert!(!class.contains("overflow"), "{class}");
    }
}
