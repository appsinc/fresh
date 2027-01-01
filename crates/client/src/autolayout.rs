//! Convert to auto layout: the plan becomes one command (0047, D-102).
//!
//! `doc::autolayout` owns the inference and is pure geometry; this module is
//! the bridge on either side of it. [`item`] reads the solved rectangles and
//! the class strings into the engine's input tree, and [`command`] turns a
//! plan into a single [`Command::Restructure`], so the wrappers, the moves
//! and the class writes apply and undo as one gesture.
//!
//! The class writes are *merges*, never replacements: a child keeps its
//! colours and sizing and sheds only its position families, and a converted
//! frame keeps everything it said and gains the flex utilities. Both go
//! through `doc::layout`'s own strip and apply, the same road every
//! inspector edit takes.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crdt::NodeId;
use doc::autolayout::{Item, Member, POSITION_FAMILIES, Plan};
use doc::class::parse;
use doc::theme::Theme;

use crate::command::{Command, NodeRef};
use crate::editor::Editor;
use crate::layout::{CLASS, Rect};

/// The engine's input tree for `node`, read from solved rectangles.
///
/// `None` when the node has no rectangle, which happens when a collaborator
/// removes it between the solve and the read. A descendant without a
/// rectangle is skipped the same way.
#[must_use]
pub fn item(editor: &Editor, node: NodeId, rects: &[Rect], theme: &Theme) -> Option<Item> {
    let rect = rects.iter().find(|r| r.node == node)?;
    let class = editor.document().get(node, CLASS).unwrap_or_default();
    let (classes, _) = parse(class, theme);
    let layout = doc::layout::Layout::read(&classes, doc::layout::Axis::Row, theme);
    let children = editor
        .children(node)
        .into_iter()
        .filter_map(|child| item(editor, child, rects, theme))
        .collect();
    Some(Item {
        id: node,
        x: rect.x,
        y: rect.y,
        w: rect.w,
        h: rect.h,
        absolute: layout.absolute,
        children,
    })
}

/// The one command that applies `plan`.
#[must_use]
pub fn command(editor: &Editor, plan: &Plan, theme: &Theme) -> Command {
    let mut inserts: Vec<(NodeId, Vec<(String, String)>)> = Vec::new();
    let mut moves: Vec<(NodeRef, NodeRef)> = Vec::new();

    for frame in &plan.frames {
        for member in &frame.order {
            match member {
                Member::Node(id) => {
                    moves.push((NodeRef::Existing(*id), NodeRef::Existing(frame.frame)));
                }
                Member::Band(band) => {
                    let wrapper = NodeRef::Inserted(inserts.len());
                    let spec = &plan.bands[*band];
                    inserts.push((
                        frame.frame,
                        alloc::vec![
                            (crate::tree::NAME.to_string(), spec.name.to_string()),
                            (crate::tree::TAG.to_string(), String::from("div")),
                            (CLASS.to_string(), spec.class.clone()),
                        ],
                    ));
                    for id in &spec.members {
                        moves.push((NodeRef::Existing(*id), wrapper));
                    }
                    // Then the wrapper itself, so the frame's children end
                    // up in the order the plan lists.
                    moves.push((wrapper, NodeRef::Existing(frame.frame)));
                }
            }
        }
    }

    // One class write per node, even when a node is both stripped (it was
    // absolute in its parent) and converted (it is a frame of its own):
    // two writes on one key would each invert to the original and the
    // second would overwrite the first on the way forward.
    let mut sets: Vec<(NodeId, String, String)> = Vec::new();
    let mut touched: Vec<NodeId> = Vec::new();
    for frame in &plan.frames {
        for node in frame.strip.iter().chain(core::iter::once(&frame.frame)) {
            if !touched.contains(node) {
                touched.push(*node);
            }
        }
    }
    for node in touched {
        let current = editor.document().get(node, CLASS).unwrap_or_default();
        let (mut classes, _) = parse(current, theme);
        if plan.frames.iter().any(|f| f.strip.contains(&node)) {
            classes = doc::layout::strip(&classes, &POSITION_FAMILIES);
        }
        if let Some(frame) = plan.frames.iter().find(|f| f.frame == node) {
            let utilities: Vec<&str> = frame.utilities.iter().map(String::as_str).collect();
            classes = doc::layout::apply(&classes, &utilities, theme);
        }
        let text = classes.text();
        if text != current {
            sets.push((node, CLASS.to_string(), text));
        }
    }

    Command::Restructure {
        inserts,
        moves,
        sets,
    }
}
