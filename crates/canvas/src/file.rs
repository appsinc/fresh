//! The deterministic 10,000-layer file: the scale proof's fixture (0046).
//!
//! This is the **scene half** of the scale proof: what the renderer sees
//! after flatten, shaped like a real product document rather than a uniform
//! grid. The document half, built from real commands and classes, lives in
//! `apps/desktop`'s scale module, because a `Scene` does not know what a
//! class is and must not (D-006 keeps this crate below the document).
//!
//! `bench::scene_of` stays where it is on purpose: a uniform grid is the
//! right apparatus for scaling laws (the 0.9 ns-per-node cull table in
//! `0005-canvas-renderer.md`), and this file is the right apparatus for
//! "a real 10k file opens and pans inside the budgets".

use crate::shadow::Shadow;
use crate::{Node, Scene};

/// How many nodes [`file_of`] puts in one top-level frame.
pub const FILE_FRAME_NODES: usize = 250;
/// One frame's artboard, in canvas units: a desktop screen.
pub const FILE_FRAME_SIZE: [f32; 2] = [1440.0, 900.0];
/// The spacing between frame origins. Wider than the frame, so frames do
/// not touch and culling has empty space to prove itself against.
const FILE_PITCH: [f32; 2] = [1720.0, 1180.0];
/// Frames per row of the file's grid.
const FILE_COLUMNS: usize = 8;

/// A tiny deterministic generator, so the file is the same bytes on every
/// machine and every run. **No clock, no platform entropy**: a benchmark
/// against a file that varies is a benchmark against nothing in particular.
struct Lcg(u64);

impl Lcg {
    /// Knuth's MMIX constants.
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }

    /// Uniform in `lo..hi`, from the high bits, which are the good ones.
    #[allow(clippy::cast_precision_loss)]
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        let unit = (self.next() >> 40) as f32 / (1u32 << 24) as f32;
        (hi - lo).mul_add(unit, lo)
    }
}

/// A deterministic 10,000-layer file, the shape of a real product document:
/// ~40 top-level frames of [`FILE_FRAME_NODES`] nodes each, with section
/// bands, cards clipped to them, text runs, borders, drop and inner shadows,
/// gradients, image fills and one frosted panel per frame.
///
/// This is the **scene half** of the scale proof (0046): what the renderer
/// sees after flatten. The document half, built from real commands and
/// classes, lives in `apps/desktop`'s scale module, because a `Scene` does
/// not know what a class is and must not (D-006 keeps this crate below the
/// document).
///
/// [`scene_of`] stays beside it on purpose: a uniform grid is the right
/// apparatus for scaling laws (the 0.9 ns-per-node cull table in
/// `0005-canvas-renderer.md`), and this file is the right apparatus for "a
/// real 10k file opens and pans inside the budgets".
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn file_of(count: usize) -> Scene {
    let mut rng = Lcg(0x5EED_F11E);
    let mut scene = Scene::default();
    let frames = count.div_ceil(FILE_FRAME_NODES);
    for frame in 0..frames {
        let origin = [
            (frame % FILE_COLUMNS) as f32 * FILE_PITCH[0],
            (frame / FILE_COLUMNS) as f32 * FILE_PITCH[1],
        ];
        let budget = FILE_FRAME_NODES.min(count - scene.len());
        file_frame(&mut scene, &mut rng, frame, origin, budget);
        if scene.len() == count {
            break;
        }
    }
    scene
}

/// One top-level frame: a plate, three section bands, and content scattered
/// inside them. `budget` counts every node including the plate and bands.
#[allow(clippy::cast_precision_loss)]
fn file_frame(scene: &mut Scene, rng: &mut Lcg, frame: usize, origin: [f32; 2], budget: usize) {
    let [w, h] = FILE_FRAME_SIZE;
    let mut left = budget;
    let mut put = |node| {
        scene.push(node);
    };
    // The artboard plate. Every fourth frame carries an elevation shadow,
    // which in the scene format is a property of the quad itself.
    let elevated = frame.is_multiple_of(4);
    put(Node {
        rect: [origin[0], origin[1], w, h],
        fill: [0.98, 0.98, 0.99, 1.0],
        border_widths: [1.0; 4],
        border: [0.85, 0.85, 0.88, 1.0],
        shadow: if elevated {
            Shadow::Quad {
                sigma: 8.0,
                pad: 24.0,
            }
        } else {
            Shadow::None
        },
        ..Node::default()
    });
    left -= 1;
    // Three section bands, the nesting a real page has: header, body, rail.
    let bands = [
        [origin[0], origin[1], w, 96.0],
        [origin[0], origin[1] + 96.0, w - 320.0, h - 96.0],
        [origin[0] + w - 320.0, origin[1] + 96.0, 320.0, h - 96.0],
    ];
    for (at, band) in bands.iter().enumerate() {
        if left == 0 {
            return;
        }
        put(Node {
            rect: *band,
            fill: [0.955, 0.955 + 0.01 * at as f32, 0.97, 1.0],
            radii: [8.0; 4],
            ..Node::default()
        });
        left -= 1;
    }
    // One frosted panel per frame, so the pan proof runs with standing blur
    // textures on screen rather than on an artificially sharp file.
    if left > 0 {
        put(Node {
            rect: [origin[0] + 40.0, origin[1] + 24.0, 280.0, 48.0],
            fill: [1.0, 1.0, 1.0, 0.55],
            radii: [12.0; 4],
            backdrop_blur: Some(8.0),
            ..Node::default()
        });
        left -= 1;
    }
    // The content: cards, text runs, images, gradients, scattered through the
    // bands and clipped to them, the way overflow-hidden children are.
    for n in 0..left {
        let band = bands[n % 3];
        let cw = rng.range(24.0, 320.0).min(band[2] - 8.0);
        let ch = rng.range(14.0, 160.0).min(band[3] - 8.0);
        let x = band[0] + rng.range(4.0, (band[2] - cw - 4.0).max(5.0));
        let y = band[1] + rng.range(4.0, (band[3] - ch - 4.0).max(5.0));
        let clip =
            (n.is_multiple_of(2)).then(|| [band[0], band[1], band[0] + band[2], band[1] + band[3]]);
        let node = if n % 5 == 1 || n % 5 == 3 {
            // A text run: the same quad, coverage-sampled. Roughly 40% of a
            // product page's layers are text.
            Node {
                rect: [x, y, cw.min(220.0), 14.0],
                fill: [0.09, 0.09, 0.11, 1.0],
                glyph: Some([0.0, 0.0, 0.25, 0.25]),
                clip,
                ..Node::default()
            }
        } else if n % 29 == 7 {
            Node {
                rect: [x, y, cw, ch],
                fill: [0.9, 0.9, 0.92, 1.0],
                radii: [6.0; 4],
                image: Some(crate::images::ImageFill {
                    key: crate::images::ImageKey::of("scale-asset"),
                    fit: crate::images::Fit::Cover,
                    position: [0.5, 0.5],
                    tile: false,
                    opacity: 1.0,
                }),
                clip,
                ..Node::default()
            }
        } else if n % 13 == 4 {
            Node {
                rect: [x, y, cw, ch],
                fill: [0.2, 0.3, 0.9, 1.0],
                radii: [8.0; 4],
                gradient: Some(crate::gradient::Gradient {
                    kind: crate::gradient::Kind::Linear { angle: 2.4 },
                    stops: [[0.15, 0.39, 0.92, 1.0], [0.56, 0.27, 0.68, 1.0], [0.0; 4]],
                    positions: [0.0, 1.0, 0.0],
                    count: 2,
                    blend: crate::gradient::LayerBlend::Normal,
                    opacity: 1.0,
                }),
                clip,
                ..Node::default()
            }
        } else if n % 19 == 9 {
            Node {
                rect: [x, y, cw, ch],
                fill: [1.0, 1.0, 1.0, 1.0],
                radii: [10.0; 4],
                shadow: Shadow::Quad {
                    sigma: 6.0,
                    pad: 18.0,
                },
                clip,
                ..Node::default()
            }
        } else if n % 43 == 21 {
            Node {
                rect: [x, y, cw, ch],
                fill: [0.93, 0.94, 0.96, 1.0],
                radii: [10.0; 4],
                shadow: Shadow::Inner([
                    crate::shadow::InnerShadow {
                        offset: [0.0, 2.0],
                        sigma: 3.0,
                        spread: 0.0,
                        colour: [0.0, 0.0, 0.0, 0.18],
                    },
                    crate::shadow::InnerShadow::NONE,
                ]),
                clip,
                ..Node::default()
            }
        } else {
            // A plain card, which is most of any file: bordered every
            // seventh so strokes are present in every frame.
            let bordered = n % 7 == 0;
            Node {
                rect: [x, y, cw, ch],
                fill: [0.86 + 0.1 * (n % 3) as f32 / 3.0, 0.88, 0.95, 1.0],
                radii: [8.0; 4],
                border_widths: if bordered { [1.0; 4] } else { [0.0; 4] },
                border: [0.78, 0.79, 0.84, 1.0],
                clip,
                ..Node::default()
            }
        };
        put(node);
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_file_is_the_size_it_says() {
        assert_eq!(super::file_of(10_000).len(), 10_000);
        assert_eq!(super::file_of(1).len(), 1);
        assert_eq!(super::file_of(251).len(), 251);
    }

    /// Determinism is what makes a measurement comparable across commits: a
    /// generator that drifted would turn every regression into an argument
    /// about the fixture. Two builds must be identical, node for node.
    #[test]
    fn the_file_is_deterministic() {
        assert_eq!(super::file_of(1_000), super::file_of(1_000));
    }

    /// The file has the mix it claims: frames, text runs, borders, shadows,
    /// gradients, images, clips and a frosted panel per frame. A generator
    /// that quietly degenerated to plain rects would still pass every budget
    /// while measuring a simpler renderer than the one we ship.
    #[test]
    fn the_file_has_the_shape_it_claims() {
        let scene = super::file_of(10_000);
        let nodes = scene.nodes();
        let frames = nodes
            .iter()
            .filter(|n| n.rect[2..] == super::FILE_FRAME_SIZE)
            .count();
        assert_eq!(frames, 40, "10,000 over 250-node frames is 40 frames");
        let count = |pred: fn(&crate::Node) -> bool| nodes.iter().filter(|n| pred(n)).count();
        let text = count(|n| n.glyph.is_some());
        assert!(
            text > 3_000,
            "a product page is heavy with text runs: {text}"
        );
        assert!(count(|n| n.border_widths[0] > 0.0) > 400, "borders");
        assert!(
            count(|n| !matches!(n.shadow, crate::shadow::Shadow::None)) > 300,
            "shadows"
        );
        assert!(count(|n| n.gradient.is_some()) > 100, "gradients");
        assert!(count(|n| n.image.is_some()) > 100, "image fills");
        assert!(count(|n| n.clip.is_some()) > 3_000, "clipped children");
        assert_eq!(
            count(|n| n.backdrop_blur.is_some()),
            40,
            "one frosted panel per frame"
        );
    }

    /// **The culling claim, checked against a brute recount.** The default
    /// view sees one frame's corner of an eight-frame-wide file, so the
    /// visible slice must be a small fraction of 10,000, and it must be
    /// exactly the nodes whose bounds overlap the view: a cap alone could be
    /// satisfied by a cull that drops visible nodes.
    #[test]
    fn the_default_view_sees_a_bounded_slice_of_the_file() {
        let scene = super::file_of(10_000);
        let at = crate::bench::placement();
        let view = crate::View::default();
        let list = scene.visible_draw_list(&view, at);
        let [vx, vy, vw, vh] = view.visible(at);
        let visible = [vx, vy, vx + vw, vy + vh];
        let brute = scene
            .nodes()
            .iter()
            .filter(|n| {
                let b = n.bounds();
                b[0] < visible[2] && b[2] > visible[0] && b[1] < visible[3] && b[3] > visible[1]
            })
            .count();
        assert_eq!(
            list.instances.len(),
            brute,
            "the cull drops nothing visible"
        );
        assert!(brute > 0, "the view is not looking at empty space");
        assert!(
            brute < scene.len() / 10,
            "{brute} of {} drawn: the cull is not bounding the draw",
            scene.len()
        );
    }
}
