//! The document's shadows, flattened for the canvas.
//!
//! Its own file rather than more of `document_scene.rs`, which sits near the
//! 800-line cap: the flatten calls these two and stays geometry. The split is
//! real, too: everything here is about what a `shadow-*` class becomes on the
//! GPU, and nothing here knows about hit tests or handles.
//!
//! **Only the document casts shadows.** The selection ring, the handles, the
//! marquee and the page's chrome edge are the editor speaking, and they are
//! built with [`canvas::Shadow::None`] where they are pushed; nothing here
//! ever sees them.

use canvas::{InnerShadow, Scene, Shadow};
use client::Editor;
use crdt::NodeId;
use doc::resolve::Active;

/// Emit one node's drop-shadow quads, immediately before the node itself:
/// under the node, over everything painted earlier.
///
/// CSS paints the first layer of a shadow list on top, so the list goes out
/// reversed: the second layer first, the first layer over it, the node over
/// both. A rotated node's quads turn with it (the spin's angle and centre are
/// the node's own), and a clipped node's quads are cut by the same ancestor
/// rect the node is.
#[allow(clippy::too_many_arguments)]
pub(crate) fn drop_shadows(
    scene: &mut Scene,
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &doc::Theme,
    spin: &crate::rotate::Spin,
    size: (f32, f32),
    radii: [f32; 4],
    clip: Option<[f32; 4]>,
    alpha: f32,
) {
    let layers = client::shadow::shadows_with(editor, node, active, library, theme);
    let rect = [
        spin.centre[0] - size.0 / 2.0,
        spin.centre[1] - size.1 / 2.0,
        size.0,
        size.1,
    ];
    for layer in layers.iter().rev() {
        scene.push(canvas::shadow::quad(
            rect,
            radii,
            spin.angle,
            layer.offset,
            layer.blur,
            layer.spread,
            [
                layer.colour[0],
                layer.colour[1],
                layer.colour[2],
                // Group opacity fades a shadow like it fades the fill.
                layer.colour[3] * alpha,
            ],
            clip,
        ));
    }
}

/// A node's inner shadows as the GPU word, resolved like its fill.
///
/// [`Shadow::None`] when the node has no `inset-shadow-*`, which is almost
/// every node: the paint rows stay zero and the fragment pays nothing. The
/// layer order flips for the same reason `drop_shadows` reverses: the shader
/// composites slot 0 first, and CSS wants the list's first layer on top.
pub(crate) fn inner_of(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &doc::Theme,
    alpha: f32,
) -> Shadow {
    let layers = client::shadow::inset_shadows_with(editor, node, active, library, theme);
    if layers.is_empty() {
        return Shadow::None;
    }
    let mut out = [InnerShadow::NONE; 2];
    for (slot, layer) in out.iter_mut().zip(layers.iter().rev()) {
        *slot = InnerShadow {
            offset: layer.offset,
            sigma: canvas::shadow::sigma(layer.blur),
            spread: layer.spread,
            colour: [
                layer.colour[0],
                layer.colour[1],
                layer.colour[2],
                layer.colour[3] * alpha,
            ],
        };
    }
    Shadow::Inner(out)
}
