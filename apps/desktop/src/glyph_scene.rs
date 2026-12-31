//! A text run as glyph quads in the scene.
//!
//! Moved out of `document_scene.rs` at the 800-line cap, and the seam is a
//! real one: this is typography becoming geometry, and nothing in it knows
//! what the document says or where a selection is. Both flattens use it: the
//! canvas (`document_scene::scene`) and the export (`export.rs`), which is
//! what keeps an exported label the same pixels the canvas showed.

use canvas::{Blend, Node, Scene};

/// Lay one run of text out as glyph quads, left to right along the baseline.
///
/// **The pen advances by the font's advance width**, which is where the next
/// character starts; stepping by the inked box instead crowds every pair of
/// letters by a fraction that compounds across a word.
///
/// `spin` is the owning node's composed rotation: the run is laid out in the
/// node's unrotated frame, then each glyph's centre rides the node's world map
/// to where the turned text actually paints. [`crate::rotate::Spin::flat`]
/// leaves everything exactly where the layout put it.
///
/// `blend` is the owning node's blend mode: text is the node's content, so a
/// multiplied card's label multiplies with it rather than punching a
/// normal-composited word through its own surface.
#[allow(clippy::too_many_arguments)]
pub(crate) fn glyphs(
    scene: &mut Scene,
    atlas: &mut typeset::atlas::Atlas,
    run: &client::layout::TextRun,
    at: [f32; 2],
    width: f32,
    fill: [f32; 4],
    clip: Option<[f32; 4]>,
    spin: &crate::rotate::Spin,
    blend: Blend,
) {
    let [x, y] = at;
    // An empty clip means the text is entirely cut away; it must not reach the
    // GPU, whose "no clip" encoding an empty word would collide with.
    if clip.is_some_and(|c| c[2] <= c[0] || c[3] <= c[1]) {
        return;
    }
    let Some(font) = typeset::face_of(run.face) else {
        return;
    };
    let Ok(cmap) = font.cmap() else { return };
    // The baseline sits an ascent below the box's top, which is what makes a
    // line of text align with the box the layout gave it.
    let baseline = y + typeset::ascent(run.face, run.size);
    // Alignment positions the pen's start inside the box the layout gave the
    // node: the run's measured width against the box's. `text-left` is zero
    // offset and the absence.
    let measured =
        typeset::measure(&run.text, run.face, run.size).map_or(0.0, |extent| extent.width);
    let mut pen = x + match run.align {
        client::layout::TextAlign::Left => 0.0,
        client::layout::TextAlign::Center => ((width - measured) / 2.0).max(0.0),
        client::layout::TextAlign::Right => (width - measured).max(0.0),
    };
    for ch in run.text.chars() {
        let Some(gid) = cmap.map_codepoint(ch as u32) else {
            continue;
        };
        if let Some(placed) = atlas.glyph(run.face, run.size, gid.0) {
            // The glyph's own centre is what turns about the node: the quad
            // rotates about itself in the shader, so moving its centre through
            // the node's map and giving it the node's angle is the whole
            // transform, with no matrix on the instance.
            let centre = spin.map.apply([
                pen + placed.left + placed.size[0] / 2.0,
                baseline - placed.top + placed.size[1] / 2.0,
            ]);
            scene.push(Node {
                rect: [
                    centre[0] - placed.size[0] / 2.0,
                    centre[1] - placed.size[1] / 2.0,
                    placed.size[0],
                    placed.size[1],
                ],
                radii: [0.0; 4],
                angle: spin.angle,
                fill,
                gradient: None,
                border_widths: [0.0; 4],
                border: [0.0; 4],
                clip,
                glyph: Some(placed.uv),
                blend,
                shadow: canvas::Shadow::None,
                ..canvas::Node::default()
            });
        }
        pen += font.advance_width(gid, Some(run.size), &[]).unwrap_or(0.0);
    }
}
