//! A text run as glyph quads in the scene.
//!
//! Moved out of `document_scene.rs` at the 800-line cap, and the seam is a
//! real one: this is typography becoming geometry, and nothing in it knows
//! what the document says or where a selection is. Both flattens use it: the
//! canvas (`document_scene::scene`) and the export (`export.rs`), which is
//! what keeps an exported label the same pixels the canvas showed.
//!
//! **The layout itself lives in `typeset::line`**: wrapping, leading,
//! tracking, alignment, ellipsis and decoration rules are arithmetic shared
//! with the measure callback and the golden suite. What this file owns is the
//! step from placed glyphs to instance quads: the atlas, the node's rotation
//! and its blend.

use canvas::{Blend, Node, Scene};

/// Lay a run of text out inside its node's box, as glyph and rule quads.
///
/// `spin` is the owning node's composed rotation: the block is laid out in
/// the node's unrotated frame, then each quad's centre rides the node's
/// world map to where the turned text actually paints.
/// [`crate::rotate::Spin::flat`] leaves everything exactly where the layout
/// put it.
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
    size: [f32; 2],
    fill: [f32; 4],
    clip: Option<[f32; 4]>,
    spin: &crate::rotate::Spin,
    blend: Blend,
) {
    let [x, y] = at;
    let [w, h] = size;
    // An empty clip means the text is entirely cut away; it must not reach the
    // GPU, whose "no clip" encoding an empty word would collide with.
    if clip.is_some_and(|c| c[2] <= c[0] || c[3] <= c[1]) {
        return;
    }
    let flow = typeset::line::flow(
        &run.text,
        &run.options(),
        run.wrap.then_some(w),
        w,
        h,
        run.align,
        run.valign,
        run.decorations,
    );
    for glyph in &flow.glyphs {
        let Some(placed) = atlas.glyph(run.face, run.size, glyph.gid) else {
            continue;
        };
        // The glyph's own centre is what turns about the node: the quad
        // rotates about itself in the shader, so moving its centre through
        // the node's map and giving it the node's angle is the whole
        // transform, with no matrix on the instance.
        let centre = spin.map.apply([
            x + glyph.x + placed.left + placed.size[0] / 2.0,
            y + glyph.baseline - placed.top + placed.size[1] / 2.0,
        ]);
        scene.push(Node {
            rect: [
                centre[0] - placed.size[0] / 2.0,
                centre[1] - placed.size[1] / 2.0,
                placed.size[0],
                placed.size[1],
            ],
            angle: spin.angle,
            fill,
            clip,
            glyph: Some(placed.uv),
            blend,
            ..Node::default()
        });
    }
    // Decoration rules: thin solid quads per line, in `decoration-<colour>`
    // when the class names one and the text's own ink otherwise, which is
    // CSS's `currentColor` default. The node's fade rides in on the ink's
    // alpha either way.
    let ink = run
        .decoration_colour
        .map_or(fill, |c| [c[0], c[1], c[2], c[3] * fill[3]]);
    for rule in &flow.rules {
        let centre = spin
            .map
            .apply([x + rule.x + rule.w / 2.0, y + rule.y + rule.h / 2.0]);
        scene.push(Node {
            rect: [
                centre[0] - rule.w / 2.0,
                centre[1] - rule.h / 2.0,
                rule.w,
                rule.h,
            ],
            angle: spin.angle,
            fill: ink,
            clip,
            blend,
            ..Node::default()
        });
    }
}
