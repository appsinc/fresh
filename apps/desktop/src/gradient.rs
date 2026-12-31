//! The gradient half of the flatten: `client`'s resolved gradient into the
//! GPU's terms.
//!
//! It lives here because it can live nowhere lower, like `blend_of` beside
//! it: `client` may not depend on `canvas` and `canvas` knows no documents,
//! so the flatten is where the reader's types meet the paint record's. Both
//! flattens use it: the canvas scene and the export.

use crdt::NodeId;
use doc::resolve::Active;

use client::Editor;
use client::gradient::{Kind, LayerBlend};

/// A node's gradient as canvas paint, resolved like its fill.
///
/// Needs the solved box because a `to corner` gradient's angle depends on it
/// (CSS aims it perpendicular to the neighbouring diagonal), and the composed
/// group `opacity` because the composite fades once, in the shader, rather
/// than layer by layer. Degrees become radians here; the reader stays in the
/// degrees CSS writes.
pub(crate) fn gradient_of(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &doc::Theme,
    w: f32,
    h: f32,
    opacity: f32,
) -> Option<canvas::Gradient> {
    let resolved = client::gradient::gradient_with(editor, node, active, library, theme)?;
    let kind = match resolved.kind {
        Kind::Linear { angle } => canvas::GradientKind::Linear {
            angle: angle.to_radians(),
        },
        Kind::LinearCorner(corner) => canvas::GradientKind::Linear {
            angle: corner.angle(w, h).to_radians(),
        },
        Kind::Radial => canvas::GradientKind::Radial,
        Kind::Conic { from } => canvas::GradientKind::Conic {
            from: from.to_radians(),
        },
    };
    let mut stops = [[0.0; 4]; 3];
    let mut positions = [0.0; 3];
    for (i, stop) in resolved.stops.iter().take(3).enumerate() {
        stops[i] = stop.colour;
        positions[i] = stop.position;
    }
    Some(canvas::Gradient {
        kind,
        stops,
        positions,
        count: resolved.stops.len() as u32,
        blend: blend_of(client::gradient::bg_blend_with(
            editor, node, active, library, theme,
        )),
        opacity,
    })
}

/// The reader's blend onto the GPU's, one arm per mode so a variant added on
/// either side is a compile error here rather than a mode that silently
/// paints normal.
const fn blend_of(blend: LayerBlend) -> canvas::LayerBlend {
    match blend {
        LayerBlend::Normal => canvas::LayerBlend::Normal,
        LayerBlend::Multiply => canvas::LayerBlend::Multiply,
        LayerBlend::Screen => canvas::LayerBlend::Screen,
        LayerBlend::Overlay => canvas::LayerBlend::Overlay,
        LayerBlend::Darken => canvas::LayerBlend::Darken,
        LayerBlend::Lighten => canvas::LayerBlend::Lighten,
        LayerBlend::ColorDodge => canvas::LayerBlend::ColorDodge,
        LayerBlend::ColorBurn => canvas::LayerBlend::ColorBurn,
        LayerBlend::HardLight => canvas::LayerBlend::HardLight,
        LayerBlend::SoftLight => canvas::LayerBlend::SoftLight,
        LayerBlend::Difference => canvas::LayerBlend::Difference,
        LayerBlend::Exclusion => canvas::LayerBlend::Exclusion,
        LayerBlend::Hue => canvas::LayerBlend::Hue,
        LayerBlend::Saturation => canvas::LayerBlend::Saturation,
        LayerBlend::Color => canvas::LayerBlend::Color,
        LayerBlend::Luminosity => canvas::LayerBlend::Luminosity,
    }
}
