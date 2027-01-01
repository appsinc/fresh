//! Fills, strokes, effects and radius, as the exact serialisations the
//! subset carries.
//!
//! The spellings here are the ones `crates/client`'s readers resolve:
//! `bg-[#HEX]` / `bg-<token>` and the gradient family from `gradient.rs`,
//! `border-*` from `paint.rs`, `shadow-[…]` / `inset-shadow-[…]` in the
//! byte format `shadow.rs` round-trips, `blur-[…]` / `backdrop-blur-[…]`
//! from `blur.rs`, and the `rounded-*` scopes from `radius.rs`. Changing a
//! spelling here without changing the reader paints a different design.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use doc::theme::Namespace;
use serde_json::Value;

use crate::report::Disposition;

use super::classes::{OPAQUE_ALPHA, alpha, hex, num};
use super::map::Ctx;
use super::value;

/// How many shadow layers one family keeps: `client::shadow::MAX_LAYERS`.
const MAX_SHADOW_LAYERS: usize = 2;

/// The node's background, from its `fills`. The subset carries one
/// background, so the topmost visible paint wins and the covered ones are
/// reported.
pub(super) fn background(node: &Value, ctx: &mut Ctx, out: &mut Vec<String>) {
    let fills = value::items(node, "fills");
    let visible: Vec<(usize, &Value)> = fills
        .iter()
        .enumerate()
        .filter(|(_, fill)| value::flag(fill, "visible", true))
        .collect();
    let Some((winner_at, winner)) = visible.last().copied() else {
        return;
    };
    for (at, _) in &visible {
        if *at != winner_at {
            ctx.report.push(
                value::id(node),
                &alloc::format!("fills[{at}]"),
                Disposition::Dropped {
                    reason: "the subset carries one background; the topmost fill wins".to_string(),
                },
            );
        }
    }
    match value::text(winner, "type") {
        Some("SOLID") => {
            if let Some(class) = solid(node, winner, winner_at, "bg", ctx) {
                out.push(class);
            }
        }
        Some("GRADIENT_LINEAR") => gradient(node, winner, Shape::Linear, ctx, out),
        Some("GRADIENT_RADIAL") => gradient(node, winner, Shape::Radial, ctx, out),
        Some("GRADIENT_ANGULAR") => gradient(node, winner, Shape::Conic, ctx, out),
        Some("IMAGE") => image(node, winner, ctx, out),
        other => ctx.report.push(
            value::id(node),
            &alloc::format!("fills[{winner_at}]"),
            Disposition::Dropped {
                reason: alloc::format!(
                    "a {} fill has no serialisation in the subset",
                    other.unwrap_or("typeless")
                ),
            },
        ),
    }
}

/// A solid paint as `<stem>-<token>` or `<stem>-[#HEX]`. A bound variable
/// or a named style resolves to a theme token; the alpha does not survive
/// (theme colours and arbitrary fills are opaque hex) and is reported.
pub(super) fn solid(
    node: &Value,
    paint: &Value,
    at: usize,
    stem: &str,
    ctx: &mut Ctx,
) -> Option<String> {
    let colour = paint.get("color")?;
    let hex = hex(colour)?;
    let opacity = value::number(paint, "opacity").unwrap_or(1.0);
    let effective = alpha(colour) * opacity;
    if effective < OPAQUE_ALPHA {
        ctx.report.push(
            value::id(node),
            &alloc::format!("{}[{at}] alpha", source_key(stem)),
            Disposition::Dropped {
                reason: alloc::format!(
                    "the fill's {}% alpha does not survive: the subset's colours \
                     are opaque hex",
                    num(effective * 100.0)
                ),
            },
        );
    }
    if let Some(token) = bound_colour(node, paint, stem, ctx) {
        return Some(alloc::format!("{stem}-{token}"));
    }
    if let Some(token) = styled_colour(node, stem, &hex, ctx) {
        return Some(alloc::format!("{stem}-{token}"));
    }
    Some(alloc::format!("{stem}-[{hex}]"))
}

/// Which `boundVariables` list feeds a stem.
fn source_key(stem: &str) -> &'static str {
    if stem == "border" { "strokes" } else { "fills" }
}

/// A colour variable bound to this paint, resolved to its token.
fn bound_colour(node: &Value, paint: &Value, stem: &str, ctx: &Ctx) -> Option<String> {
    let alias = paint
        .get("boundVariables")
        .and_then(|b| b.get("color"))
        .or_else(|| {
            let list = node.get("boundVariables")?.get(source_key(stem))?;
            list.as_array()?.first()
        })?;
    let id = value::text(alias, "id")?;
    match ctx.variables.get(id) {
        Some((Namespace::Color, token)) => Some(token.clone()),
        _ => None,
    }
}

/// A named Figma style on this node's fill or stroke, landed as a colour
/// token carrying the style's name. The REST document names the style but
/// never carries its value, so the value is this node's own paint.
fn styled_colour(node: &Value, stem: &str, hex: &str, ctx: &mut Ctx) -> Option<String> {
    let key = if stem == "border" { "stroke" } else { "fill" };
    let style_id = value::text(node.get("styles")?, key)?;
    if let Some(existing) = ctx.style_tokens.get(style_id) {
        return Some(existing.clone());
    }
    let (name, kind) = ctx.styles.get(style_id)?.clone();
    if kind != "FILL" {
        return None;
    }
    let token = ctx.tokens.add(Namespace::Color, &name, hex);
    ctx.style_tokens.insert(style_id.to_string(), token.clone());
    Some(token)
}

enum Shape {
    Linear,
    Radial,
    Conic,
}

/// A gradient paint as the `bg-linear-*` / `bg-radial` / `bg-conic` family
/// with `from`/`via`/`to` stops: two kept ends, one kept middle, the rest
/// reported (the subset carries three stops).
fn gradient(node: &Value, paint: &Value, shape: Shape, ctx: &mut Ctx, out: &mut Vec<String>) {
    let stops = value::items(paint, "gradientStops");
    if stops.len() < 2 {
        ctx.report.push(
            value::id(node),
            "gradient",
            Disposition::Dropped {
                reason: "a gradient needs two stops to paint".to_string(),
            },
        );
        return;
    }
    match shape {
        Shape::Linear => out.push(match angle_of(paint) {
            Some(0) => "bg-linear-to-t".to_string(),
            Some(90) => "bg-linear-to-r".to_string(),
            Some(180) => "bg-linear-to-b".to_string(),
            Some(270) => "bg-linear-to-l".to_string(),
            Some(deg) => alloc::format!("bg-linear-[{deg}deg]"),
            None => "bg-linear-to-b".to_string(),
        }),
        Shape::Radial => out.push("bg-radial".to_string()),
        Shape::Conic => out.push(match angle_of(paint) {
            Some(0) | None => "bg-conic".to_string(),
            Some(deg) => alloc::format!("bg-conic-{deg}"),
        }),
    }

    // The ends, then the middle stop nearest halfway when there are three or
    // more. Everything else is dropped by name rather than silently.
    let first = &stops[0];
    let last = &stops[stops.len() - 1];
    let via_at = (stops.len() > 2).then(|| nearest_half(stops));
    let mut faded = false;
    for (at, stop) in stops.iter().enumerate() {
        let kept = at == 0 || at == stops.len() - 1 || Some(at) == via_at;
        if !kept {
            ctx.report.push(
                value::id(node),
                &alloc::format!("gradient stop {at}"),
                Disposition::Dropped {
                    reason: "the subset's gradients carry from, via and to: three stops"
                        .to_string(),
                },
            );
        }
        if stop.get("color").is_some_and(|c| alpha(c) < OPAQUE_ALPHA) {
            faded = true;
        }
    }
    if faded {
        ctx.report.push(
            value::id(node),
            "gradient stop alpha",
            Disposition::Dropped {
                reason: "gradient stop alpha does not survive: stops are opaque hex".to_string(),
            },
        );
    }
    stop_classes("from", first, 0.0, out);
    if let Some(via) = via_at {
        stop_classes("via", &stops[via], 0.5, out);
    }
    stop_classes("to", last, 1.0, out);
}

/// The middle stop closest to the 50% mark.
fn nearest_half(stops: &[Value]) -> usize {
    let mut best = 1usize;
    let mut distance = f64::MAX;
    for (at, stop) in stops.iter().enumerate().take(stops.len() - 1).skip(1) {
        let position = value::number(stop, "position").unwrap_or(0.5);
        let d = libm::fabs(position - 0.5);
        if d < distance {
            distance = d;
            best = at;
        }
    }
    best
}

/// One stop's colour and, when it is not the default, its position.
fn stop_classes(stem: &str, stop: &Value, default: f64, out: &mut Vec<String>) {
    let Some(hex) = stop.get("color").and_then(hex) else {
        return;
    };
    out.push(alloc::format!("{stem}-[{hex}]"));
    let position = value::number(stop, "position").unwrap_or(default);
    if libm::fabs(position - default) > 0.005 {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a stop position is 0..=1 by the API's contract, clamped here"
        )]
        let percent = libm::round(position.clamp(0.0, 1.0) * 100.0) as u16;
        out.push(alloc::format!("{stem}-{percent}%"));
    }
}

/// The CSS angle of a gradient's axis: 0 up, clockwise, from the first two
/// handle positions (start and end of the gradient line, y down).
fn angle_of(paint: &Value) -> Option<i32> {
    let handles = value::items(paint, "gradientHandlePositions");
    let (p0, p1) = (handles.first()?, handles.get(1)?);
    let dx = value::number(p1, "x")? - value::number(p0, "x")?;
    let dy = value::number(p1, "y")? - value::number(p0, "y")?;
    if dx == 0.0 && dy == 0.0 {
        return None;
    }
    let degrees = libm::atan2(dx, -dy) * 180.0 / core::f64::consts::PI;
    #[allow(
        clippy::cast_possible_truncation,
        reason = "rounded and wrapped into 0..360"
    )]
    Some(((libm::round(degrees) as i32) % 360 + 360) % 360)
}

/// An image fill: the Phase D asset class, steered by Figma's scale mode.
fn image(node: &Value, paint: &Value, ctx: &mut Ctx, out: &mut Vec<String>) {
    let Some(reference) = value::text(paint, "imageRef") else {
        ctx.report.push(
            value::id(node),
            "image fill",
            Disposition::Dropped {
                reason: "the image paint names no imageRef".to_string(),
            },
        );
        return;
    };
    let Some(asset) = ctx.resources.images.get(reference) else {
        ctx.report.push(
            value::id(node),
            &alloc::format!("image {reference}"),
            Disposition::Dropped {
                reason: "the image bytes could not be fetched from the API".to_string(),
            },
        );
        return;
    };
    out.push(doc::assets::class_for(asset));
    match value::text(paint, "scaleMode") {
        Some("FILL") => out.push("bg-cover".to_string()),
        Some("FIT") => out.push("bg-contain".to_string()),
        Some("TILE") => out.push("bg-repeat".to_string()),
        Some("CROP") => ctx.report.push(
            value::id(node),
            "scaleMode=CROP",
            Disposition::Dropped {
                reason: "cropped image fills have no transform in the subset; the image \
                         arrives uncropped"
                    .to_string(),
            },
        ),
        // STRETCH is CSS background's own default: no class.
        _ => {}
    }
}

/// The node's stroke, as the border family. One colour (the topmost solid
/// stroke), per-side or uniform widths, dashed when a dash pattern is set.
pub(super) fn stroke(node: &Value, ctx: &mut Ctx, out: &mut Vec<String>) {
    let strokes = value::items(node, "strokes");
    let visible: Vec<(usize, &Value)> = strokes
        .iter()
        .enumerate()
        .filter(|(_, paint)| value::flag(paint, "visible", true))
        .collect();
    let Some((at, winner)) = visible.last().copied() else {
        return;
    };
    if value::text(winner, "type") != Some("SOLID") {
        ctx.report.push(
            value::id(node),
            &alloc::format!("strokes[{at}]"),
            Disposition::Dropped {
                reason: "only a solid stroke maps to a border colour".to_string(),
            },
        );
        return;
    }

    let weights = node.get("individualStrokeWeights");
    let uniform = value::number(node, "strokeWeight").unwrap_or(1.0);
    match weights {
        Some(sides) => {
            let mut any = false;
            for (key, stem) in [
                ("top", "border-t"),
                ("right", "border-r"),
                ("bottom", "border-b"),
                ("left", "border-l"),
            ] {
                let weight = value::number(sides, key).unwrap_or(0.0);
                if weight > 0.0 {
                    out.push(width_class(stem, weight));
                    any = true;
                }
            }
            if !any {
                return;
            }
        }
        None if uniform > 0.0 => {
            if (uniform - 1.0).abs() < 0.01 {
                out.push("border".to_string());
            } else {
                out.push(width_class("border", uniform));
            }
        }
        None => return,
    }

    if let Some(class) = solid(node, winner, at, "border", ctx) {
        out.push(class);
    }
    if !value::items(node, "strokeDashes").is_empty() {
        out.push("border-dashed".to_string());
    }
    if let Some(align) = value::text(node, "strokeAlign")
        && align != "INSIDE"
    {
        ctx.report.push(
            value::id(node),
            &alloc::format!("strokeAlign={align}"),
            Disposition::Dropped {
                reason: "CSS borders draw inside the box, so the outline shifts \
                         inward by its weight"
                    .to_string(),
            },
        );
    }
}

/// A border width: Tailwind's bare pixel integer when it is one, the
/// arbitrary length otherwise.
fn width_class(stem: &str, weight: f64) -> String {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "checked integral and positive"
    )]
    if weight > 0.0 && libm::fabs(weight - libm::round(weight)) < 0.005 {
        alloc::format!("{stem}-{}", libm::round(weight) as u64)
    } else {
        alloc::format!("{stem}-[{}px]", num(weight))
    }
}

/// The node's effects: drop and inner shadows in `client::shadow`'s exact
/// arbitrary spelling, layer and background blurs through the blur family.
pub(super) fn effects(node: &Value, ctx: &mut Ctx, out: &mut Vec<String>) {
    let mut drops: Vec<String> = Vec::new();
    let mut insets: Vec<String> = Vec::new();
    for (at, effect) in value::items(node, "effects").iter().enumerate() {
        if !value::flag(effect, "visible", true) {
            continue;
        }
        match value::text(effect, "type") {
            Some(kind @ ("DROP_SHADOW" | "INNER_SHADOW")) => {
                let family = if kind == "DROP_SHADOW" {
                    &mut drops
                } else {
                    &mut insets
                };
                if family.len() == MAX_SHADOW_LAYERS {
                    ctx.report.push(
                        value::id(node),
                        &alloc::format!("effects[{at}]"),
                        Disposition::Dropped {
                            reason: "the subset keeps two shadow layers per family".to_string(),
                        },
                    );
                    continue;
                }
                if let Some(layer) = shadow_layer(effect) {
                    family.push(layer);
                }
            }
            Some("LAYER_BLUR") => {
                if let Some(radius) = value::number(effect, "radius").filter(|r| *r > 0.0) {
                    out.push(alloc::format!("blur-[{}px]", num(radius)));
                }
            }
            Some("BACKGROUND_BLUR") => {
                if let Some(radius) = value::number(effect, "radius").filter(|r| *r > 0.0) {
                    out.push(alloc::format!("backdrop-blur-[{}px]", num(radius)));
                }
            }
            other => ctx.report.push(
                value::id(node),
                &alloc::format!("effects[{at}]"),
                Disposition::Dropped {
                    reason: alloc::format!(
                        "a {} effect has no serialisation in the subset",
                        other.unwrap_or("typeless")
                    ),
                },
            ),
        }
    }
    if !drops.is_empty() {
        out.push(alloc::format!("shadow-[{}]", drops.join(",")));
    }
    if !insets.is_empty() {
        out.push(alloc::format!("inset-shadow-[{}]", insets.join(",")));
    }
}

/// One shadow layer in the exact byte format `client::shadow::utility`
/// writes and `parse_list` reads back: underscores for spaces, the modern
/// slash-alpha rgb form.
fn shadow_layer(effect: &Value) -> Option<String> {
    let offset = effect.get("offset")?;
    let (dx, dy) = (
        value::number(offset, "x").unwrap_or(0.0),
        value::number(offset, "y").unwrap_or(0.0),
    );
    let blur = value::number(effect, "radius").unwrap_or(0.0);
    let spread = value::number(effect, "spread").unwrap_or(0.0);
    let colour = effect.get("color")?;
    let byte = |key: &str| -> u8 {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to a channel before the cast"
        )]
        {
            libm::round(value::number(colour, key).unwrap_or(0.0).clamp(0.0, 1.0) * 255.0) as u8
        }
    };
    let a = libm::round(alpha(colour) * 100.0) / 100.0;
    Some(alloc::format!(
        "{}px_{}px_{}px_{}px_rgb({}_{}_{}_/_{})",
        num(dx),
        num(dy),
        num(blur),
        num(spread),
        byte("r"),
        byte("g"),
        byte("b"),
        num(a),
    ))
}

/// The node's corner radii: uniform `rounded-[..]`, or per-corner when the
/// four disagree. The order Figma sends is top-left, top-right, bottom-right,
/// bottom-left, which is CSS's own.
pub(super) fn radius(node: &Value, out: &mut Vec<String>) {
    let corners = value::items(node, "rectangleCornerRadii");
    if corners.len() == 4 {
        let radii: Vec<f64> = corners.iter().map(|c| c.as_f64().unwrap_or(0.0)).collect();
        if radii.windows(2).all(|pair| pair[0] == pair[1]) {
            if radii[0] > 0.0 {
                out.push(alloc::format!("rounded-[{}px]", num(radii[0])));
            }
            return;
        }
        for (stem, value) in ["rounded-tl", "rounded-tr", "rounded-br", "rounded-bl"]
            .iter()
            .zip(&radii)
        {
            if *value > 0.0 {
                out.push(alloc::format!("{stem}-[{}px]", num(*value)));
            }
        }
        return;
    }
    if let Some(radius) = value::number(node, "cornerRadius").filter(|r| *r > 0.0) {
        out.push(alloc::format!("rounded-[{}px]", num(radius)));
    }
}
