//! The tree walk: REST nodes to document nodes.
//!
//! Layout is the todo's table: auto-layout frames arrive as flex with
//! direction, gap, padding and per-axis sizing (hug, fill, fixed);
//! absolutely positioned children arrive as `absolute` plus insets; text
//! arrives as `#text`; vectors arrive as rendered SVG when the API provided
//! one and as a clearly labelled placeholder when it did not. Every node
//! accounts for itself in the report.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use doc::jsx::Node;
use doc::jsx::node::key;
use doc::theme::Namespace;
use serde_json::Value;

use crate::report::{Disposition, Report};

use super::autolayout;
use super::classes::{self, num, px};
use super::components::Registry;
use super::tokens::Tokens;
use super::value;
use super::{Resources, paint, text};

/// Everything the walk reads and writes.
pub(super) struct Ctx<'a> {
    pub resources: &'a Resources,
    pub tokens: Tokens,
    pub report: Report,
    /// Style id to `(name, styleType)`, from the file's `styles` dict.
    pub styles: BTreeMap<String, (String, String)>,
    /// Style id to the minted colour token name, preventing spurious `-2`
    /// suffixes when two nodes share one style id.
    pub style_tokens: BTreeMap<String, String>,
    /// Variable id to its theme token, from the variables payload.
    pub variables: BTreeMap<String, (Namespace, String)>,
    pub components: Registry,
    /// Run pure-absolute frames through `doc::autolayout::plan()`.
    pub convert_auto_layout: bool,
}

/// One node's `absoluteBoundingBox`: `(x, y, width, height)`.
pub(super) type Bbox = (f64, f64, f64, f64);

/// A mapped child paired with its source bounding box for optional auto-layout
/// conversion.
pub(super) type MappedChild = (Option<Bbox>, Node);

/// Where a node is being placed: what its parent is like.
#[derive(Clone, Copy)]
pub(super) struct Slot {
    /// The parent's absolute box, for an absolute child's insets.
    pub bbox: Option<Bbox>,
    /// Whether the parent lays its children out (auto layout).
    pub flow: bool,
    /// The parent's main axis, deciding what a fill spells.
    pub horizontal: bool,
    /// A top-level frame on a page: sized, in the page row, never absolute.
    pub top: bool,
}

impl Slot {
    const fn page() -> Self {
        Self {
            bbox: None,
            flow: true,
            horizontal: true,
            top: true,
        }
    }

    /// Where a component definition's root sits: sized, in flow.
    pub(super) const fn definition() -> Self {
        Self::page()
    }

    /// The slot this node offers its own children.
    fn inside(node: &Value, horizontal_fallback: bool) -> Self {
        let mode = value::text(node, "layoutMode");
        Self {
            bbox: value::bbox(node),
            flow: matches!(mode, Some("HORIZONTAL" | "VERTICAL")),
            horizontal: match mode {
                Some("VERTICAL") => false,
                Some("HORIZONTAL") => true,
                _ => horizontal_fallback,
            },
            top: false,
        }
    }
}

/// Every page of the file: `(name, frames)`.
pub(super) fn pages(document: &Value, ctx: &mut Ctx) -> Vec<(String, Vec<Node>)> {
    let mut out = Vec::new();
    for canvas in value::items(document, "children") {
        if value::text(canvas, "type") != Some("CANVAS") {
            continue;
        }
        let mut frames = Vec::new();
        for child in value::items(canvas, "children") {
            if let Some(node) = map_node(child, Slot::page(), ctx) {
                frames.push(node);
            }
        }
        out.push((value::name(canvas).to_string(), frames));
    }
    out
}

/// One REST node into one document node, or `None` when nothing arrives.
pub(super) fn map_node(node: &Value, slot: Slot, ctx: &mut Ctx) -> Option<Node> {
    if value::flag(node, "isMask", false) {
        ctx.report.push(
            value::id(node),
            value::name(node),
            Disposition::Dropped {
                reason: "masks have no clipping primitive in the subset".to_string(),
            },
        );
        return None;
    }
    let kind = value::text(node, "type").unwrap_or("?");
    match kind {
        "COMPONENT" | "COMPONENT_SET" => {
            if ctx.components.placing() {
                // Definitions were already mapped and reported during
                // `components::collect`; placing a leaf here avoids both a
                // double visit and a spurious `Mapped` on a dropped set.
                return placed_component(node, ctx).map(|name| {
                    let mut leaf = shell(node, slot, ctx);
                    leaf.set(key::TAG, &name);
                    leaf
                });
            }
            let mapped = frame(node, slot, ctx);
            if mapped.is_some() {
                ctx.report.push(value::id(node), kind, Disposition::Mapped);
            }
            mapped
        }
        "FRAME" | "GROUP" | "RECTANGLE" | "SECTION" => {
            let mapped = frame(node, slot, ctx);
            if mapped.is_some() {
                ctx.report.push(value::id(node), kind, Disposition::Mapped);
            }
            mapped
        }
        "TEXT" => {
            let mapped = text_node(node, slot, ctx);
            ctx.report.push(value::id(node), kind, Disposition::Mapped);
            Some(mapped)
        }
        "ELLIPSE" => {
            let mut mapped = frame(node, slot, ctx)?;
            merge_classes(
                &mut mapped,
                &["rounded-full".to_string()],
                ctx,
                value::id(node),
            );
            ctx.report.push(value::id(node), kind, Disposition::Mapped);
            Some(mapped)
        }
        "INSTANCE" => super::components::instance(node, slot, ctx),
        "VECTOR" | "LINE" | "STAR" | "REGULAR_POLYGON" | "POLYGON" | "BOOLEAN_OPERATION" => {
            vector(node, slot, ctx)
        }
        other => {
            ctx.report.push(
                value::id(node),
                other,
                Disposition::Dropped {
                    reason: alloc::format!("a {other} node has no equivalent in a web document"),
                },
            );
            None
        }
    }
}

/// A container or plain box, with its children.
pub(super) fn frame(node: &Value, slot: Slot, ctx: &mut Ctx) -> Option<Node> {
    let mut out = shell(node, slot, ctx);
    let mut classes: Vec<String> = Vec::new();
    layout(node, ctx, &mut classes);
    paint::background(node, ctx, &mut classes);
    paint::stroke(node, ctx, &mut classes);
    paint::effects(node, ctx, &mut classes);
    paint::radius(node, &mut classes);
    misc(node, ctx, &mut classes);
    merge_classes(&mut out, &classes, ctx, value::id(node));

    let inner = Slot::inside(node, slot.horizontal);
    let mut children: Vec<MappedChild> = Vec::new();
    for child in value::items(node, "children") {
        if let Some(mapped) = map_node(child, inner, ctx) {
            children.push((value::bbox(child), mapped));
        }
    }
    if ctx.convert_auto_layout && !inner.flow && value::text(node, "type") != Some("COMPONENT_SET")
    {
        autolayout::apply_or_push(node, &mut out, children, ctx);
    } else {
        for (_, mapped) in children {
            out.push(mapped);
        }
    }
    Some(out)
}

/// In the page walk, a COMPONENT node whose definition registered places an
/// instance of itself rather than a second copy of the layers.
fn placed_component(node: &Value, ctx: &Ctx) -> Option<String> {
    if !matches!(
        value::text(node, "type"),
        Some("COMPONENT" | "COMPONENT_SET")
    ) {
        return None;
    }
    if !ctx.components.placing() {
        return None;
    }
    // A set places its first registered variant.
    let own = ctx.components.resolve(value::id(node));
    let first_child = value::items(node, "children")
        .first()
        .and_then(|child| ctx.components.resolve(value::id(child)));
    own.or(first_child).map(ToString::to_string)
}

/// The bare node: tag, name, and its geometry classes already merged.
pub(super) fn shell(node: &Value, slot: Slot, ctx: &mut Ctx) -> Node {
    let mut out = Node::element("div");
    out.set("prop:name", value::name(node));
    let mut classes: Vec<String> = Vec::new();
    geometry(node, slot, ctx, &mut classes);
    merge_classes(&mut out, &classes, ctx, value::id(node));
    out
}

/// Parse-gate `extra` against the import's theme and merge it onto the
/// node's class property.
pub(super) fn merge_classes(node: &mut Node, extra: &[String], ctx: &mut Ctx, id: &str) {
    if extra.is_empty() {
        return;
    }
    let mut joined: Vec<String> = Vec::new();
    if let Some(standing) = node.get(key::CLASS) {
        joined.push(standing.to_string());
    }
    joined.extend(extra.iter().cloned());
    let class = classes::finish(&joined, &ctx.tokens.theme, id, &mut ctx.report);
    if !class.is_empty() {
        node.set(key::CLASS, &class);
    }
}

/// Position and size: in flow (hug, fill, fixed per axis) or absolute with
/// insets from the parent's box.
fn geometry(node: &Value, slot: Slot, ctx: &mut Ctx, out: &mut Vec<String>) {
    let bbox = value::bbox(node);
    let absolute =
        !slot.top && (!slot.flow || value::text(node, "layoutPositioning") == Some("ABSOLUTE"));

    if absolute {
        out.push("absolute".to_string());
        if let (Some((x, y, _, _)), Some((px_, py, _, _))) = (bbox, slot.bbox) {
            out.push(px("left", x - px_));
            out.push(px("top", y - py));
        }
        if let Some((_, _, w, h)) = bbox {
            if fixes_axis(node, true) {
                out.push(px("w", w));
            } else {
                out.push("w-fit".to_string());
            }
            if fixes_axis(node, false) {
                out.push(px("h", h));
            } else {
                out.push("h-fit".to_string());
            }
        }
        report_absolute(node, ctx, bbox, slot.bbox);
        return;
    }

    let Some((_, _, w, h)) = bbox else {
        return;
    };
    if slot.top {
        out.push(px("w", w));
        out.push(px("h", h));
        return;
    }
    out.push(match sizing(node, true, slot) {
        Sizing::Fixed => px("w", w),
        Sizing::Hug => "w-fit".to_string(),
        Sizing::Fill => {
            if slot.horizontal {
                "flex-1".to_string()
            } else {
                "w-full".to_string()
            }
        }
    });
    out.push(match sizing(node, false, slot) {
        Sizing::Fixed => px("h", h),
        Sizing::Hug => "h-fit".to_string(),
        Sizing::Fill => {
            if slot.horizontal {
                "h-full".to_string()
            } else {
                "flex-1".to_string()
            }
        }
    });
}

fn report_absolute(
    node: &Value,
    ctx: &mut Ctx,
    bbox: Option<(f64, f64, f64, f64)>,
    parent: Option<(f64, f64, f64, f64)>,
) {
    if let (Some((x, y, _, _)), Some((px_, py, _, _))) = (bbox, parent) {
        ctx.report.push(
            value::id(node),
            &alloc::format!("absolute at ({}, {})", num(x - px_), num(y - py)),
            Disposition::Mapped,
        );
    }
}

enum Sizing {
    Fixed,
    Hug,
    Fill,
}

/// Whether an absolute node's box fixes one axis. Text can hug; everything
/// else keeps the box the API measured.
fn fixes_axis(node: &Value, horizontal: bool) -> bool {
    if value::text(node, "type") == Some("TEXT") {
        let (fixed_w, fixed_h) = text::fixed_axes(node);
        return if horizontal { fixed_w } else { fixed_h };
    }
    true
}

/// One axis's sizing: the explicit `layoutSizing*` when the API sent it,
/// the older sizing-mode and grow/align flags otherwise.
fn sizing(node: &Value, horizontal: bool, slot: Slot) -> Sizing {
    let explicit = value::text(
        node,
        if horizontal {
            "layoutSizingHorizontal"
        } else {
            "layoutSizingVertical"
        },
    );
    match explicit {
        Some("HUG") => return Sizing::Hug,
        Some("FILL") => return Sizing::Fill,
        Some("FIXED") => return Sizing::Fixed,
        _ => {}
    }

    // Along the parent's main axis, growing is filling; across it,
    // stretching is.
    if slot.horizontal == horizontal {
        if value::number(node, "layoutGrow").unwrap_or(0.0) > 0.0 {
            return Sizing::Fill;
        }
    } else if value::text(node, "layoutAlign") == Some("STRETCH") {
        return Sizing::Fill;
    }

    // An auto-layout frame's own AUTO sizing modes mean hug.
    let own_horizontal = match value::text(node, "layoutMode") {
        Some("HORIZONTAL") => Some(true),
        Some("VERTICAL") => Some(false),
        _ => None,
    };
    if let Some(main_horizontal) = own_horizontal {
        let key = if horizontal == main_horizontal {
            "primaryAxisSizingMode"
        } else {
            "counterAxisSizingMode"
        };
        if value::text(node, key) == Some("AUTO") {
            return Sizing::Hug;
        }
    }
    if value::text(node, "type") == Some("TEXT") {
        let (fixed_w, fixed_h) = text::fixed_axes(node);
        let fixed = if horizontal { fixed_w } else { fixed_h };
        if !fixed {
            return Sizing::Hug;
        }
    }
    Sizing::Fixed
}

/// The auto-layout container classes.
fn layout(node: &Value, ctx: &mut Ctx, out: &mut Vec<String>) {
    let horizontal = match value::text(node, "layoutMode") {
        Some("HORIZONTAL") => true,
        Some("VERTICAL") => false,
        _ => return,
    };
    out.push("flex".to_string());
    out.push(if horizontal { "flex-row" } else { "flex-col" }.to_string());
    ctx.report.push(
        value::id(node),
        if horizontal {
            "layoutMode=HORIZONTAL"
        } else {
            "layoutMode=VERTICAL"
        },
        Disposition::Mapped,
    );

    let wraps = value::text(node, "layoutWrap") == Some("WRAP");
    if wraps {
        out.push("flex-wrap".to_string());
    }

    let between = value::text(node, "primaryAxisAlignItems") == Some("SPACE_BETWEEN");
    let gap = value::number(node, "itemSpacing").unwrap_or(0.0);
    let cross_gap = value::number(node, "counterAxisSpacing");
    if !between {
        if let Some(token) = bound_spacing(node, "itemSpacing", ctx) {
            out.push(alloc::format!("gap-{token}"));
        } else if wraps && cross_gap.is_some_and(|cross| (cross - gap).abs() > 0.005) {
            let cross = cross_gap.unwrap_or(0.0);
            let (main_stem, cross_stem) = if horizontal {
                ("gap-x", "gap-y")
            } else {
                ("gap-y", "gap-x")
            };
            out.push(px(main_stem, gap));
            out.push(px(cross_stem, cross));
        } else if gap > 0.0 {
            out.push(px("gap", gap));
        }
    }

    padding(node, ctx, out);

    match value::text(node, "primaryAxisAlignItems") {
        Some("CENTER") => out.push("justify-center".to_string()),
        Some("MAX") => out.push("justify-end".to_string()),
        Some("SPACE_BETWEEN") => out.push("justify-between".to_string()),
        _ => {}
    }
    // Figma's counter-axis default is MIN; CSS's is stretch, so the default
    // is written rather than omitted.
    out.push(
        match value::text(node, "counterAxisAlignItems") {
            Some("CENTER") => "items-center",
            Some("MAX") => "items-end",
            Some("BASELINE") => "items-baseline",
            _ => "items-start",
        }
        .to_string(),
    );
}

/// The padding box, in the tightest shorthand that is exact.
fn padding(node: &Value, ctx: &mut Ctx, out: &mut Vec<String>) {
    let mut tokens: BTreeMap<&str, String> = BTreeMap::new();
    for (key, side) in [
        ("paddingTop", "pt"),
        ("paddingRight", "pr"),
        ("paddingBottom", "pb"),
        ("paddingLeft", "pl"),
    ] {
        if let Some(token) = bound_spacing(node, key, ctx) {
            tokens.insert(side, token);
        }
    }
    if !tokens.is_empty() {
        for (side, key) in [
            ("pt", "paddingTop"),
            ("pr", "paddingRight"),
            ("pb", "paddingBottom"),
            ("pl", "paddingLeft"),
        ] {
            match tokens.get(side) {
                Some(token) => out.push(alloc::format!("{side}-{token}")),
                None => {
                    let v = value::number(node, key).unwrap_or(0.0);
                    if v > 0.0 {
                        out.push(px(side, v));
                    }
                }
            }
        }
        return;
    }

    let top = value::number(node, "paddingTop").unwrap_or(0.0);
    let right = value::number(node, "paddingRight").unwrap_or(0.0);
    let bottom = value::number(node, "paddingBottom").unwrap_or(0.0);
    let left = value::number(node, "paddingLeft").unwrap_or(0.0);
    let same = |a: f64, b: f64| (a - b).abs() < 0.005;
    if same(top, right) && same(right, bottom) && same(bottom, left) {
        if top > 0.0 {
            out.push(px("p", top));
        }
    } else if same(top, bottom) && same(left, right) {
        if left > 0.0 {
            out.push(px("px", left));
        }
        if top > 0.0 {
            out.push(px("py", top));
        }
    } else {
        for (side, v) in [("pt", top), ("pr", right), ("pb", bottom), ("pl", left)] {
            if v > 0.0 {
                out.push(px(side, v));
            }
        }
    }
}

/// A spacing variable bound to one layout field, as its token.
fn bound_spacing(node: &Value, field: &str, ctx: &Ctx) -> Option<String> {
    let alias = node.get("boundVariables")?.get(field)?;
    let id = value::text(alias, "id")?;
    match ctx.variables.get(id) {
        Some((Namespace::Spacing, token)) => Some(token.clone()),
        _ => None,
    }
}

/// Opacity, visibility, clipping, and the rotation this slice does not carry.
fn misc(node: &Value, ctx: &mut Ctx, out: &mut Vec<String>) {
    if !value::flag(node, "visible", true) {
        out.push("hidden".to_string());
    }
    if let Some(opacity) = value::number(node, "opacity")
        && opacity < 1.0
    {
        #[allow(clippy::cast_possible_truncation, reason = "a percentage")]
        if let Some(class) = doc::layout::opacity_utility((opacity * 100.0) as f32) {
            out.push(class);
        }
    }
    if value::flag(node, "clipsContent", false) {
        out.push("overflow-hidden".to_string());
    }
    if let Some(rotation) = value::number(node, "rotation")
        && libm::fabs(rotation) > 0.001
    {
        ctx.report.push(
            value::id(node),
            "rotation",
            Disposition::Dropped {
                reason: "rotation is not part of this import slice; the layer arrives \
                         unrotated"
                    .to_string(),
            },
        );
    }
}

/// A TEXT node: `#text`, its words, and the section-10 classes.
fn text_node(node: &Value, slot: Slot, ctx: &mut Ctx) -> Node {
    let mut out = shell(node, slot, ctx);
    out.set(key::TAG, doc::jsx::TEXT_TAG);
    out.set(key::TEXT, &text::content(node));
    let mut classes: Vec<String> = Vec::new();
    text::classes(node, ctx, &mut classes);
    paint::effects(node, ctx, &mut classes);
    misc(node, ctx, &mut classes);
    merge_classes(&mut out, &classes, ctx, value::id(node));
    out
}

/// A vector: the rendered SVG when the API gave one, a labelled placeholder
/// when it did not. Either way the report says which.
fn vector(node: &Value, slot: Slot, ctx: &mut Ctx) -> Option<Node> {
    let id = value::id(node).to_string();
    let kind = value::text(node, "type").unwrap_or("VECTOR").to_string();
    if let Some(source) = ctx.resources.svgs.get(&id).cloned()
        && let Some(svg) = doc::jsx::svg::read(&source)
    {
        let mut out = shell(node, slot, ctx);
        for (key, value) in svg.props() {
            out.set(&key, &value);
        }
        ctx.report.push(
            &id,
            &alloc::format!("{kind} as rendered svg"),
            Disposition::Mapped,
        );
        return Some(out);
    }

    let mut out = shell(node, slot, ctx);
    let mut classes: Vec<String> = Vec::new();
    paint::background(node, ctx, &mut classes);
    misc(node, ctx, &mut classes);
    classes.push("border".to_string());
    classes.push("border-dashed".to_string());
    merge_classes(&mut out, &classes, ctx, &id);
    out.set(
        "prop:name",
        &alloc::format!("{} (vector placeholder)", value::name(node)),
    );
    ctx.report.push(
        &id,
        &kind,
        Disposition::Dropped {
            reason: "the vector's rendered SVG was unavailable, so a placeholder \
                     frame stands where it was"
                .to_string(),
        },
    );
    Some(out)
}
