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

/// Where a node's box sits inside its parent, all in canvas units: offsets
/// from each edge plus both sizes. What the constraint choices measure from.
fn box_in_parent(editor: &client::Editor, node: crdt::NodeId) -> Option<BoxInParent> {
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
    let own = *rects.iter().find(|r| r.node == node)?;
    let (parent, _) = editor.document().placement(node)?;
    let parent_rect = rects.iter().find(|r| r.node == parent)?;
    Some(BoxInParent {
        left: own.x - parent_rect.x,
        top: own.y - parent_rect.y,
        right: (parent_rect.x + parent_rect.w) - (own.x + own.w),
        bottom: (parent_rect.y + parent_rect.h) - (own.y + own.h),
    })
}

struct BoxInParent {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

/// The words the two constraint menus show, read from the classes alone:
/// which insets are set, and whether a margin is doing the centring.
pub(crate) fn constraint_words(
    editor: &client::Editor,
    node: crdt::NodeId,
) -> (&'static str, &'static str) {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    let layout = client::layout::layout_of_with(
        editor,
        node,
        client::layout::parent_axis(editor, node, &theme),
        doc::Active::light(),
        &library,
        &theme,
    );
    let classes = client::component::classes(editor, node, &library, &theme);
    let has = |token: &str| classes.split_whitespace().any(|t| t == token);
    let horizontal = if has("mx-auto") {
        "Centre"
    } else {
        match (layout.inset[3].is_some(), layout.inset[1].is_some()) {
            (true, true) => "Left and right",
            (false, true) => "Right",
            _ => "Left",
        }
    };
    let vertical = if has("my-auto") {
        "Centre"
    } else {
        match (layout.inset[0].is_some(), layout.inset[2].is_some()) {
            (true, true) => "Top and bottom",
            (false, true) => "Bottom",
            _ => "Top",
        }
    };
    (horizontal, vertical)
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
        // An explicit inset is exact; a side anchored elsewhere (right-,
        // centred) still has a position, and the solve knows it. "Auto"
        // survives only when even the solve cannot place the node.
        let solved = offset_in_parent(editor, node);
        let show = |inset: Option<f32>, solved: Option<f32>| {
            inset
                .or(solved)
                .map_or_else(|| "Auto".to_owned(), |px| format!("{}", px.round()))
        };
        return Info {
            x: show(layout.inset[3], solved.map(|(x, _)| x)),
            y: show(layout.inset[0], solved.map(|(_, y)| y)),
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

    /// One pick from a constraint menu (D-29b): re-anchor an absolute node
    /// to an edge, both edges, or the centre, keeping it exactly where it
    /// is. Every choice is one class write, so one undo step.
    pub(crate) fn choose_constraint(&mut self, horizontal: bool, choice: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(own) = box_in_parent(&self.doc.editor, node) else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let u = |stem: &str, px: f32| doc::layout::spacing_utility(stem, px.round(), &theme);
        let (drop, apply): (&[&str], Vec<String>) = if horizontal {
            match choice {
                "start" => (&["right-", "inset-x-", "mx-"], vec![u("left", own.left)]),
                "end" => (&["left-", "inset-x-", "mx-"], vec![u("right", own.right)]),
                "both" => (
                    &["inset-x-", "mx-"],
                    vec![u("left", own.left), u("right", own.right)],
                ),
                "center" => (
                    &["left-", "right-", "inset-x-"],
                    vec!["inset-x-0".to_owned(), "mx-auto".to_owned()],
                ),
                _ => return,
            }
        } else {
            match choice {
                "start" => (&["bottom-", "inset-y-", "my-"], vec![u("top", own.top)]),
                "end" => (&["top-", "inset-y-", "my-"], vec![u("bottom", own.bottom)]),
                "both" => (
                    &["inset-y-", "my-"],
                    vec![u("top", own.top), u("bottom", own.bottom)],
                ),
                "center" => (
                    &["top-", "bottom-", "inset-y-"],
                    vec!["inset-y-0".to_owned(), "my-auto".to_owned()],
                ),
                _ => return,
            }
        };
        let utilities: Vec<&str> = apply.iter().map(String::as_str).collect();
        let value = client::layout::reshape(&self.doc.editor, node, drop, &utilities, &theme);
        self.set_class(node, value);
    }

    /// The Position block's flip buttons (0045): `-scale-x-100` /
    /// `-scale-y-100` through the same merge as every class write. Turning
    /// one off strips its family in every variant, like every remove: a
    /// `dark:-scale-x-100` left behind would be a button that lies.
    pub(crate) fn toggle_flip(&mut self, horizontal: bool) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let (x, y) = client::layout::flips_with(
            &self.doc.editor,
            node,
            doc::Active::light(),
            &library,
            &theme,
        );
        let on = if horizontal { x } else { y };
        let value = if on {
            let family: &[&str] = if horizontal {
                &["-scale-x-"]
            } else {
                &["-scale-y-"]
            };
            let current = self
                .doc
                .editor
                .document()
                .get(node, client::layout::CLASS)
                .unwrap_or_default();
            crate::picker::drop_family_everywhere(current, family)
        } else {
            let utility = if horizontal {
                "-scale-x-100"
            } else {
                "-scale-y-100"
            };
            client::layout::rewrite(&self.doc.editor, node, &[utility], &theme)
        };
        self.set_class(node, value);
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

    /// D-29b's constraint picks: each re-anchors without moving the box,
    /// and each is one class write.
    #[test]
    fn constraint_picks_reanchor_without_moving() {
        let mut s = crate::State::default();
        crate::scenes::scene_live(&mut s);
        let page = s.active_page().expect("a page");
        let frame = s.doc.editor.children(page)[0];
        let child = *s.doc.editor.children(frame).last().expect("children");
        s.doc.editor.selection_mut().select(child);
        s.toggle_absolute();

        let before = super::info(&s.doc.editor, child);
        let class_of = |s: &crate::State| {
            s.doc
                .editor
                .document()
                .get(child, client::layout::CLASS)
                .unwrap_or_default()
                .to_owned()
        };
        assert_eq!(super::constraint_words(&s.doc.editor, child).0, "Left");

        s.choose_constraint(true, "end");
        let class = class_of(&s);
        assert!(
            class.contains("right-") && !class.contains("left-"),
            "Right re-anchors and drops the left: {class}",
        );
        assert_eq!(super::constraint_words(&s.doc.editor, child).0, "Right");
        let after = super::info(&s.doc.editor, child);
        assert_eq!(after.x, before.x, "the box did not move");

        s.choose_constraint(true, "both");
        let class = class_of(&s);
        assert!(
            class.contains("left-") && class.contains("right-"),
            "{class}"
        );
        assert_eq!(
            super::constraint_words(&s.doc.editor, child).0,
            "Left and right",
        );

        s.choose_constraint(true, "center");
        let class = class_of(&s);
        assert!(
            class.contains("mx-auto") && class.contains("inset-x-0"),
            "Centre is the margin, not a frozen offset: {class}",
        );
        assert_eq!(super::constraint_words(&s.doc.editor, child).0, "Centre");

        s.choose_constraint(false, "end");
        let class = class_of(&s);
        assert!(
            class.contains("bottom-") && !class.contains("top-"),
            "{class}",
        );
    }

    /// The flip buttons toggle `-scale-x-100` / `-scale-y-100` independently,
    /// and off strips the family in every variant, like every remove.
    #[test]
    fn flips_toggle_their_classes_and_strip_across_variants() {
        let mut s = crate::State::default();
        crate::scenes::scene_live(&mut s);
        let page = s.active_page().expect("a page");
        let frame = s.doc.editor.children(page)[0];
        s.doc.editor.selection_mut().select(frame);
        let class_of = |s: &crate::State| {
            s.doc
                .editor
                .document()
                .get(frame, client::layout::CLASS)
                .unwrap_or_default()
                .to_owned()
        };
        let flips = |s: &crate::State| {
            let theme = crate::document::theme(&s.doc.editor);
            let library = client::component::library(&s.doc.editor);
            client::layout::flips_with(&s.doc.editor, frame, doc::Active::light(), &library, &theme)
        };

        s.toggle_flip(true);
        assert!(class_of(&s).contains("-scale-x-100"));
        assert_eq!(flips(&s), (true, false));
        s.toggle_flip(false);
        assert_eq!(flips(&s), (true, true), "the two axes are independent");

        s.toggle_flip(true);
        let class = class_of(&s);
        assert!(!class.contains("scale-x"), "off is absence: {class}");
        assert!(class.contains("-scale-y-100"), "{class}");

        // A variant-prefixed flip goes with the base one, like every remove.
        let seeded = format!("{} dark:-scale-y-100", class_of(&s));
        s.set_class(frame, seeded);
        s.toggle_flip(false);
        let class = class_of(&s);
        assert!(
            !class.contains("scale-y"),
            "every variant stripped: {class}"
        );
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
