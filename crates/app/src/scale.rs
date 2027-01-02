//! The Scale tool (K): proportional scale, written as classes (0046).
//!
//! Armed with `K`, dragging a corner of the selection scales it as a group
//! and writes the scaled lengths back, **never a transform**: the file a
//! scale produces is the file somebody would have drawn at that size.
//!
//! **What scales**, per selected node, all in one history step:
//!
//! - the box: a fixed width or height, token or arbitrary, becomes the
//!   scaled arbitrary length. Hug and Fill are not lengths and stay.
//! - the position: an absolute node's insets, about the selection's
//!   top-left, so a multi-selection scales as one shape.
//! - corner radii, uniform or per corner.
//! - stroke widths, uniform or per side: Figma scales stroke weight and
//!   so do we.
//! - a text node's font size.
//!
//! **What does not scale**, stated rather than implied: padding, gap and
//! margins; min/max bounds; shadows and blurs; leading and tracking (the
//! size carries the proportion; metrics keep their own values); flow
//! children's order; and **descendants' own fixed lengths**: auto layout
//! reflows what is inside the scaled box, but a grandchild's `w-[50px]`
//! stays its own. Scaling a deep fixed-size composition is a bigger
//! gesture than v1's scale claims to be, and claiming it quietly would be
//! a lie about half the tree.
//!
//! A scaled token detaches: `w-8` at 2x becomes `w-[64px]`, which is what
//! "this exact size now" means once the value leaves the scale.

use crate::State;

/// A scaled length, spelled the way every arbitrary length here is: whole
/// numbers bare, anything else to one decimal.
fn px(value: f32) -> String {
    if (value - value.round()).abs() < 0.005 {
        format!("{}", value.round() as i64)
    } else {
        format!("{value:.1}")
    }
}

impl State {
    /// Scale every selected node by `factor`, one history step.
    pub(crate) fn scale_selection(&mut self, factor: f32) {
        if !factor.is_finite() || factor <= 0.01 || (factor - 1.0).abs() < 1e-4 {
            return;
        }
        let nodes = self.selection_nodes();
        if nodes.is_empty() {
            return;
        }
        // The anchor: the selection's top-left over its absolute members,
        // so a group scales as one shape rather than each box about its
        // own corner.
        let mut origin = (f32::INFINITY, f32::INFINITY);
        for node in &nodes {
            let info = crate::position::info(&self.doc.editor, *node);
            if info.editable
                && let (Ok(x), Ok(y)) = (info.x.parse::<f32>(), info.y.parse::<f32>())
            {
                origin.0 = origin.0.min(x);
                origin.1 = origin.1.min(y);
            }
        }
        let library = client::component::library(&self.doc.editor);
        self.set_class_on_selection(|editor, node, theme| {
            let mut drops: Vec<&str> = Vec::new();
            let mut adds: Vec<String> = Vec::new();

            // The box: only a fixed dimension is a length to scale.
            let layout = client::layout::layout_of_with(
                editor,
                node,
                client::layout::parent_axis(editor, node, theme),
                doc::Active::light(),
                &library,
                theme,
            );
            if let doc::layout::Sizing::Fixed(w) = layout.width {
                adds.push(format!("w-[{}px]", px(w * factor)));
            }
            if let doc::layout::Sizing::Fixed(h) = layout.height {
                adds.push(format!("h-[{}px]", px(h * factor)));
            }

            // The position, about the group's top-left. The opposite
            // anchors go, exactly as a drag's re-anchor does.
            let info = crate::position::info(editor, node);
            if info.editable
                && let (Ok(x), Ok(y)) = (info.x.parse::<f32>(), info.y.parse::<f32>())
            {
                let nx = origin.0 + (x - origin.0) * factor;
                let ny = origin.1 + (y - origin.1) * factor;
                drops.extend(["right-", "bottom-", "inset-", "inset-x-", "inset-y-"]);
                adds.push(format!("left-[{}px]", px(nx)));
                adds.push(format!("top-[{}px]", px(ny)));
            }

            // Corner radii: uniform stays uniform, a disagreement scales
            // per corner over whatever base it refines.
            let radii = crate::document::radii_of(editor, node);
            if radii.iter().any(|r| *r > 0.0) {
                let uniform = radii.iter().all(|r| (r - radii[0]).abs() < 0.01);
                if uniform {
                    drops.extend([
                        "rounded-t-",
                        "rounded-r-",
                        "rounded-b-",
                        "rounded-l-",
                        "rounded-tl-",
                        "rounded-tr-",
                        "rounded-br-",
                        "rounded-bl-",
                    ]);
                    adds.push(format!("rounded-[{}px]", px(radii[0] * factor)));
                } else {
                    for (stem, radius) in [
                        ("rounded-tl", radii[0]),
                        ("rounded-tr", radii[1]),
                        ("rounded-br", radii[2]),
                        ("rounded-bl", radii[3]),
                    ] {
                        adds.push(format!("{stem}-[{}px]", px(radius * factor)));
                    }
                }
            }

            // Stroke weight, Figma's way.
            if let Some((_, widths)) =
                client::paint::stroke_with(editor, node, doc::Active::light(), &library, theme)
                && widths.iter().any(|w| *w > 0.0)
            {
                let uniform = widths.iter().all(|w| (w - widths[0]).abs() < 0.01);
                if uniform {
                    drops.extend(["border-t-", "border-r-", "border-b-", "border-l-"]);
                    let scaled = widths[0] * factor;
                    if (scaled - scaled.round()).abs() < 0.005 {
                        adds.push(format!("border-{}", scaled.round() as i64));
                    } else {
                        adds.push(format!("border-[{}px]", px(scaled)));
                    }
                } else {
                    for (stem, width) in [
                        ("border-t", widths[0]),
                        ("border-r", widths[1]),
                        ("border-b", widths[2]),
                        ("border-l", widths[3]),
                    ] {
                        adds.push(format!("{stem}-[{}px]", px(width * factor)));
                    }
                }
            }

            // A text node's size rides the scale; its metrics keep their
            // own values.
            if editor.document().get(node, client::tree::TAG) == Some(doc::jsx::TEXT_TAG)
                && let Some(run) =
                    client::layout::text_of(editor, node, doc::Active::light(), &library, theme)
            {
                adds.push(format!("text-[{}px]", px(run.size * factor)));
            }

            if adds.is_empty() {
                return None;
            }
            let add_refs: Vec<&str> = adds.iter().map(String::as_str).collect();
            Some(client::layout::reshape(
                editor, node, &drops, &add_refs, theme,
            ))
        });
    }
}

#[cfg(test)]
mod tests {
    /// Two absolute boxes at 2x: sizes, insets about the group's top-left,
    /// radius, stroke and the untouched families, as exact class writes.
    #[test]
    fn a_two_x_scale_writes_the_exact_lengths() {
        let mut s = crate::live::fixture::empty_file();
        s.insert_frame(600.0, 400.0);
        let frame = s.doc.editor.selection().key().expect("the frame");
        let insert = |s: &mut crate::State, class: &str| {
            s.doc
                .run(client::Command::Insert {
                    parent: frame,
                    place: client::Place::Last,
                    props: vec![
                        (client::tree::TAG.to_string(), "div".to_owned()),
                        (client::layout::CLASS.to_string(), class.to_owned()),
                    ],
                })
                .expect("the insert lands")
                .ops
                .iter()
                .find_map(|op| match op {
                    crdt::Op::InsertNode { node, .. } => Some(*node),
                    _ => None,
                })
                .expect("a node id")
        };
        let a = insert(
            &mut s,
            "absolute left-[10px] top-[20px] w-[50px] h-[40px] rounded-[4px] border-2 p-4",
        );
        let b = insert(&mut s, "absolute left-[110px] top-[20px] w-[50px] h-[40px]");
        s.doc.editor.selection_mut().set([a, b]);
        let depth = s.doc.editor.history().undo_depth();

        s.scale_selection(2.0);

        let class_a = s
            .doc
            .editor
            .document()
            .get(a, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned();
        for expected in [
            "left-[10px]",
            "top-[20px]",
            "w-[100px]",
            "h-[80px]",
            "rounded-[8px]",
            "border-4",
        ] {
            assert!(class_a.contains(expected), "{expected}: {class_a}");
        }
        // Padding is not a scaled family, and the doc says so.
        assert!(class_a.contains("p-4"), "padding stays: {class_a}");

        let class_b = s
            .doc
            .editor
            .document()
            .get(b, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned();
        for expected in ["left-[210px]", "top-[20px]", "w-[100px]", "h-[80px]"] {
            assert!(class_b.contains(expected), "{expected}: {class_b}");
        }

        // One gesture, one step, both restored together.
        assert_eq!(s.doc.editor.history().undo_depth(), depth + 1);
        s.undo();
        let back = s
            .doc
            .editor
            .document()
            .get(b, client::layout::CLASS)
            .unwrap_or_default();
        assert!(back.contains("left-[110px]"), "{back}");
        assert!(back.contains("w-[50px]"), "{back}");
    }

    /// A text node's size scales; Hug boxes gain no length they never had.
    #[test]
    fn a_text_node_scales_its_font_size_and_a_hug_box_stays_hug() {
        let mut s = crate::live::fixture::empty_file();
        s.insert_frame(600.0, 400.0);
        s.choose_tool(crate::tools::Tool::Text);
        s.insert_here();
        let text = s.doc.editor.selection().key().expect("the text layer");
        s.set_type("text-2xl");

        s.doc.editor.selection_mut().select(text);
        s.scale_selection(2.0);
        let class = s
            .doc
            .editor
            .document()
            .get(text, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned();
        // The seed theme's 2xl is 24px, so 2x detaches to the arbitrary 48.
        assert!(class.contains("text-[48px]"), "{class}");
        assert!(!class.contains("text-2xl"), "the token detached: {class}");
        assert!(!class.contains("w-["), "no length invented: {class}");
    }

    /// The letter arms it, and a factor that means nothing writes nothing.
    #[test]
    fn k_arms_the_scale_tool_and_a_unit_factor_is_a_no_op() {
        let press = rune::KeyEvent {
            key: rune::Key::Text("k".to_owned()),
            mods: rune::Mods::default(),
        };
        assert_eq!(
            crate::keys::tool(&press),
            Some(crate::tools::Tool::Scale),
            "K arms Scale",
        );

        let mut s = crate::live::fixture::empty_file();
        s.insert_frame(600.0, 400.0);
        let depth = s.doc.editor.history().undo_depth();
        s.scale_selection(1.0);
        s.scale_selection(0.0);
        s.scale_selection(f32::NAN);
        assert_eq!(s.doc.editor.history().undo_depth(), depth, "no empty step");
    }
}
