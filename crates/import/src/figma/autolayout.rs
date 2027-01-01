//! Optional conversion of pure-absolute Figma frames through
//! `doc::autolayout::plan()`.
//!
//! When enabled, a non-auto-layout frame whose mapped direct children all carry
//! `absoluteBoundingBox` geometry is handed to the shared planner. A frame
//! that converts cleanly receives the inferred flex utilities, strips the
//! position families from its direct children, wraps any clustered bands in
//! `Row`/`Column` frames, and logs a `Normalised` entry. A frame the planner
//! refuses stays absolute with its insets and logs a concise `Dropped` entry
//! carrying the refusal reason.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use doc::autolayout::{Item, Member, POSITION_FAMILIES, plan};
use doc::jsx::Node;
use doc::jsx::node::key;
use serde_json::Value;

use crate::report::Disposition;

use super::map::{Ctx, MappedChild, merge_classes};
use super::value;

/// Either convert `children` into an auto-layout plan inside `out`, or leave
/// them untouched as absolute children and record the refusal.
pub(super) fn apply_or_push(
    node: &Value,
    out: &mut Node,
    children: Vec<MappedChild>,
    ctx: &mut Ctx,
) {
    let Some((fx, fy, fw, fh)) = value::bbox(node) else {
        push_all(out, children);
        return;
    };
    if children.len() < 2 {
        push_all(out, children);
        return;
    }
    let mut items = Vec::with_capacity(children.len());
    for (index, (bbox, _)) in children.iter().enumerate() {
        let Some((x, y, w, h)) = *bbox else {
            push_all(out, children);
            return;
        };
        items.push(Item {
            id: (index + 1) as u64,
            x: cast_f32(x),
            y: cast_f32(y),
            w: cast_f32(w),
            h: cast_f32(h),
            absolute: true,
            children: Vec::new(),
        });
    }

    let root = Item {
        id: 0,
        x: cast_f32(fx),
        y: cast_f32(fy),
        w: cast_f32(fw),
        h: cast_f32(fh),
        absolute: false,
        children: items,
    };

    let result = plan(&root, &ctx.tokens.theme);
    let node_id = value::id(node);
    match result {
        Ok(planned) => {
            let Some(frame_plan) = planned.frames.first() else {
                push_all(out, children);
                return;
            };
            merge_classes(out, &frame_plan.utilities, ctx, node_id);

            let mut nodes: Vec<Option<Node>> =
                children.into_iter().map(|(_, child)| Some(child)).collect();
            for child_id in &frame_plan.strip {
                if let Some(Some(child)) = nodes.get_mut((*child_id as usize).saturating_sub(1)) {
                    strip_position(child);
                }
            }

            for member in &frame_plan.order {
                match member {
                    Member::Node(child_id) => {
                        if let Some(slot) = nodes.get_mut((*child_id as usize).saturating_sub(1))
                            && let Some(child) = slot.take()
                        {
                            out.push(child);
                        }
                    }
                    Member::Band(band_index) => {
                        let band = &planned.bands[*band_index];
                        let mut wrapper = Node::element("div");
                        wrapper.set("prop:name", band.name);
                        let band_classes: Vec<String> = band
                            .class
                            .split_whitespace()
                            .map(ToString::to_string)
                            .collect();
                        merge_classes(&mut wrapper, &band_classes, ctx, node_id);
                        for member_id in &band.members {
                            if let Some(slot) =
                                nodes.get_mut((*member_id as usize).saturating_sub(1))
                                && let Some(child) = slot.take()
                            {
                                wrapper.push(child);
                            }
                        }
                        out.push(wrapper);
                    }
                }
            }

            ctx.report.push(
                node_id,
                "auto-layout conversion",
                Disposition::Normalised {
                    to: frame_plan.utilities.join(" "),
                },
            );
        }
        Err(refuse) => {
            push_all(out, children);
            ctx.report.push(
                node_id,
                "auto-layout conversion",
                Disposition::Dropped {
                    reason: alloc::format!("kept absolute: {refuse}"),
                },
            );
        }
    }
}

fn push_all(out: &mut Node, children: Vec<MappedChild>) {
    for (_, child) in children {
        out.push(child);
    }
}

/// Remove the position utility families a converted child no longer needs.
fn strip_position(node: &mut Node) {
    let Some(class) = node.get(key::CLASS) else {
        return;
    };
    let kept: Vec<&str> = class
        .split_whitespace()
        .filter(|token| {
            let bare = token.strip_prefix('-').unwrap_or(token);
            !POSITION_FAMILIES.iter().any(|family| {
                if family.ends_with('-') {
                    bare.starts_with(family)
                } else {
                    bare == *family
                }
            })
        })
        .collect();
    if kept.is_empty() {
        node.remove(key::CLASS);
    } else {
        node.set(key::CLASS, &kept.join(" "));
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "canvas coordinates fit in f32"
)]
const fn cast_f32(v: f64) -> f32 {
    v as f32
}

#[cfg(test)]
mod tests {
    use super::super::{Options, Resources, map_file_with};
    use crate::report::Disposition;
    use serde_json::json;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn converts_a_clean_absolute_column_and_strips_child_positions() {
        let doc = json!({
            "name": "Col",
            "document": { "children": [{ "type": "CANVAS", "id": "0:1", "name": "P", "children": [
                {
                    "type": "FRAME",
                    "id": "1:1",
                    "name": "Stack",
                    "absoluteBoundingBox": { "x": 0, "y": 0, "width": 200, "height": 140 },
                    "children": [
                        {
                            "type": "RECTANGLE",
                            "id": "1:2",
                            "name": "A",
                            "absoluteBoundingBox": { "x": 20, "y": 20, "width": 160, "height": 40 }
                        },
                        {
                            "type": "RECTANGLE",
                            "id": "1:3",
                            "name": "B",
                            "absoluteBoundingBox": { "x": 20, "y": 80, "width": 160, "height": 40 }
                        }
                    ]
                }
            ]}]}
        })
        .to_string();

        let prepared = map_file_with(
            &doc,
            &Resources::default(),
            None,
            Options {
                convert_auto_layout: true,
            },
        )
        .expect("maps");
        let stack = &prepared.pages[0].frames[0];
        let stack_class = stack
            .props
            .iter()
            .find(|(k, _)| k == "class")
            .map(|(_, v)| v.as_str())
            .unwrap_or_default();
        assert!(stack_class.contains("flex"), "{stack_class}");
        assert!(stack_class.contains("flex-col"), "{stack_class}");
        assert!(stack_class.contains("gap-[20px]"), "{stack_class}");
        for child in &stack.children {
            let class = child
                .props
                .iter()
                .find(|(k, _)| k == "class")
                .map(|(_, v)| v.as_str())
                .unwrap_or_default();
            assert!(!class.contains("absolute"), "{class}");
            assert!(!class.contains("left-"), "{class}");
            assert!(!class.contains("top-"), "{class}");
        }
        assert!(prepared.report.entries.iter().any(|entry| {
            entry.node == "1:1"
                && entry.item == "auto-layout conversion"
                && matches!(entry.disposition, Disposition::Normalised { .. })
        }));
    }

    #[test]
    fn converts_banded_rows_into_wrapper_frames() {
        let doc = json!({
            "name": "Grid",
            "document": { "children": [{ "type": "CANVAS", "id": "0:1", "name": "P", "children": [
                {
                    "type": "FRAME",
                    "id": "2:1",
                    "name": "Panel",
                    "absoluteBoundingBox": { "x": 0, "y": 0, "width": 220, "height": 140 },
                    "children": [
                        { "type": "RECTANGLE", "id": "2:2", "name": "A", "absoluteBoundingBox": { "x": 10, "y": 10, "width": 90, "height": 50 } },
                        { "type": "RECTANGLE", "id": "2:3", "name": "B", "absoluteBoundingBox": { "x": 120, "y": 10, "width": 90, "height": 50 } },
                        { "type": "RECTANGLE", "id": "2:4", "name": "C", "absoluteBoundingBox": { "x": 10, "y": 80, "width": 90, "height": 50 } },
                        { "type": "RECTANGLE", "id": "2:5", "name": "D", "absoluteBoundingBox": { "x": 120, "y": 80, "width": 90, "height": 50 } }
                    ]
                }
            ]}]}
        })
        .to_string();

        let prepared = map_file_with(
            &doc,
            &Resources::default(),
            None,
            Options {
                convert_auto_layout: true,
            },
        )
        .expect("maps");
        let panel = &prepared.pages[0].frames[0];
        assert_eq!(panel.children.len(), 2, "two Row bands");
        for band in &panel.children {
            assert_eq!(band.children.len(), 2);
            let name = band
                .props
                .iter()
                .find(|(k, _)| k == "prop:name")
                .map(|(_, v)| v.as_str());
            assert_eq!(name, Some("Row"));
        }
    }

    #[test]
    fn refuses_overlapping_children_and_reports_the_reason() {
        let doc = json!({
            "name": "Overlap",
            "document": { "children": [{ "type": "CANVAS", "id": "0:1", "name": "P", "children": [
                {
                    "type": "FRAME",
                    "id": "3:1",
                    "name": "Collage",
                    "absoluteBoundingBox": { "x": 0, "y": 0, "width": 200, "height": 200 },
                    "children": [
                        { "type": "RECTANGLE", "id": "3:2", "name": "A", "absoluteBoundingBox": { "x": 10, "y": 10, "width": 100, "height": 100 } },
                        { "type": "RECTANGLE", "id": "3:3", "name": "B", "absoluteBoundingBox": { "x": 50, "y": 50, "width": 100, "height": 100 } }
                    ]
                }
            ]}]}
        })
        .to_string();

        let prepared = map_file_with(
            &doc,
            &Resources::default(),
            None,
            Options {
                convert_auto_layout: true,
            },
        )
        .expect("maps");
        let collage = &prepared.pages[0].frames[0];
        for child in &collage.children {
            let class = child
                .props
                .iter()
                .find(|(k, _)| k == "class")
                .map(|(_, v)| v.as_str())
                .unwrap_or_default();
            assert!(class.contains("absolute"), "{class}");
        }
        assert!(prepared.report.entries.iter().any(|entry| {
            entry.node == "3:1"
                && entry.item == "auto-layout conversion"
                && matches!(
                    &entry.disposition,
                    Disposition::Dropped { reason } if reason.contains("overlap")
                )
        }));
    }
}
