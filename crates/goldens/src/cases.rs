//! The golden cases: every scene the exact path must match Chrome on.
//!
//! Split from `scene.rs` at the 800-line cap; the types stay there, the
//! inventory lives here.

use canvas::{Blend, LayerBlend, Node, Scene};

use crate::scene::{Case, Drop, Gradient, Img, Rect, Shape, srgb_to_rgba};

pub fn cases() -> Vec<Case> {
    vec![
        // **The regression case.** `#2563EB` is the exact colour the shader
        // de-gammaed to `#0420D5` for a week (D-065). A flat square of it, big
        // enough that no edge is involved.
        Case {
            name: "flat-fills",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 96.0, 96.0, 0x2563EB),
                Rect::solid(144.0, 16.0, 96.0, 96.0, 0xFF2121),
            ],
        },
        // Mid-greys, which survive a gamma almost unchanged — the reason the
        // de-gamma bug hid for a week behind a canvas of grey artboards. Here
        // as the control: if only this case passes, the harness is insensitive.
        Case {
            name: "greys",
            width: 256,
            height: 128,
            background: 0x141416,
            rects: vec![
                Rect::solid(16.0, 16.0, 96.0, 96.0, 0x808080),
                Rect::solid(144.0, 16.0, 96.0, 96.0, 0xECEDEE),
            ],
        },
        // Four different radii on one node. The quadrant select in the shader
        // is the thing under test: a swapped pair renders a plausible-looking
        // rounded rect with the wrong corner cut, which no uniform case
        // can catch.
        Case {
            name: "corner-radii",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 96.0, 96.0, 0x7828C8).corners([32.0, 0.0, 16.0, 8.0]),
                Rect::solid(144.0, 16.0, 96.0, 96.0, 0xF5A524).corners([0.0, 48.0, 0.0, 48.0]),
            ],
        },
        // Uneven border widths. The per-side inner box is the thing under
        // test: with four different widths a swapped pair or a mirrored
        // inset renders a plausible border that is simply on the wrong
        // sides, which the uniform case can never catch. The square one
        // exercises the straight-edge insets, the rounded one the corner
        // radius reduction against CSS's own inner-edge geometry.
        Case {
            name: "border-sides",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 96.0, 96.0, 0xECEDEE)
                    .bordered_sides([8.0, 2.0, 4.0, 12.0], 0x11181C),
                Rect::solid(144.0, 16.0, 96.0, 96.0, 0xECEDEE)
                    .rounded(20.0)
                    .bordered_sides([10.0, 10.0, 2.0, 2.0], 0x2563EB),
            ],
        },
        // **The dash cases, square corners, both styles.** The pattern is
        // Chrome's measured one (`canvas::dash` pins the numbers): the
        // 4px dash at 8 on 4 off, the 2px dash held at 6 on by the 6px
        // floor, and the dotted squares at w on w off, all fitted corner
        // to corner with the gaps stretched. The geometries repeat the
        // probes the pattern was measured from, so the fit under diff is
        // the verified one. Rounded dashed corners are a documented cut
        // (the pattern follows the side's axis, Chrome bends around the
        // arc), so no rounded case stands here.
        Case {
            name: "border-dashed",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 200.0, 96.0, 0xECEDEE)
                    .bordered(4.0, 0x11181C)
                    .dashed(),
                Rect::solid(228.0, 16.0, 20.0, 96.0, 0xFFFFFF)
                    .bordered(2.0, 0x2563EB)
                    .dashed(),
            ],
        },
        Case {
            name: "border-dotted",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 200.0, 96.0, 0xFFFFFF)
                    .bordered(4.0, 0x11181C)
                    .dotted(),
                Rect::solid(228.0, 16.0, 20.0, 96.0, 0xFFFFFF)
                    .bordered(6.0, 0xF31260)
                    .dotted(),
            ],
        },
        // A child overflowing an overflow-hidden parent is visibly cut. The
        // child sticks out of the parent on the right and the bottom; the
        // overhang must not paint.
        Case {
            name: "clip",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(32.0, 24.0, 80.0, 80.0, 0x11181C),
                Rect::solid(72.0, 48.0, 120.0, 100.0, 0xF31260)
                    .clipped_to(32.0, 24.0, 112.0, 104.0),
            ],
        },
        Case {
            name: "rounded-and-bordered",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 96.0, 96.0, 0x17C964).rounded(16.0),
                Rect::solid(144.0, 16.0, 96.0, 96.0, 0xFAFAFA)
                    .rounded(8.0)
                    .bordered(4.0, 0x006FEE),
            ],
        },
        // **The blend cases, on channel values of exactly 0 and 1.** Chrome
        // composites `mix-blend-mode` on encoded sRGB bytes while our target
        // blends in linear light; the transfer function fixes both 0.0 and
        // 1.0, so these colours agree byte-for-byte in both spaces and the
        // diff tests blending without testing the colour space. Mid values
        // diverge by design and are pinned by value in `tests/golden.rs`.
        //
        // Multiply: yellow over magenta keeps only the shared red channel.
        Case {
            name: "blend-multiply",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 120.0, 96.0, 0xFF00FF),
                Rect::solid(72.0, 32.0, 168.0, 64.0, 0xFFFF00).blended(Blend::Multiply),
            ],
        },
        // Screen: red over blue lightens the overlap to magenta; over the
        // black background, screen is the identity.
        Case {
            name: "blend-screen",
            width: 256,
            height: 128,
            background: 0x000000,
            rects: vec![
                Rect::solid(16.0, 16.0, 120.0, 96.0, 0xFF0000),
                Rect::solid(72.0, 32.0, 168.0, 64.0, 0x0000FF).blended(Blend::Screen),
            ],
        },
        // Plus-lighter: red plus green sums to yellow; red plus magenta
        // saturates the red channel, which is the clamp both sides share.
        Case {
            name: "blend-plus",
            width: 256,
            height: 128,
            background: 0x000000,
            rects: vec![
                Rect::solid(16.0, 16.0, 120.0, 96.0, 0xFF0000),
                Rect::solid(72.0, 32.0, 168.0, 64.0, 0x00FF00).blended(Blend::Plus),
            ],
        },
        // **The shadow cases.** The drop shadows keep their blur small and
        // their colour opaque on purpose: the blend unit composites in
        // linear light while Chrome composites in sRGB bytes (the same split
        // the blend cases document above), and the two agree only where the
        // composite lands on a channel's 0 or 1. An opaque black shadow
        // agrees in its umbra and in the clear, so what diverges is the
        // falloff band alone, and a small sigma keeps that band inside the
        // harness's pixel budget. The translucent, wide-blur shapes real
        // documents use are pinned by value in `tests/golden.rs` instead.
        //
        // A drop shadow on a rounded rect over white: offset down-right, the
        // node covering the shadow's own footprint except the visible wing.
        Case {
            name: "shadow-drop",
            width: 512,
            height: 224,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(96.0, 48.0, 96.0, 96.0, 0xECEDEE)
                    .rounded(12.0)
                    .shadowed(Drop {
                        dx: 6.0,
                        dy: 6.0,
                        blur: 4.0,
                        spread: 0.0,
                        colour: 0x000000,
                        alpha: 1.0,
                    }),
                Rect::solid(304.0, 48.0, 96.0, 96.0, 0x2563EB)
                    .rounded(24.0)
                    .shadowed(Drop {
                        dx: 0.0,
                        dy: 8.0,
                        blur: 3.0,
                        spread: 0.0,
                        colour: 0x000000,
                        alpha: 1.0,
                    }),
            ],
        },
        // Offset plus spread: the shadow box is a different size from the
        // node, which is the geometry a diff can catch and a unit test on
        // the constructor cannot prove reached the browser's own notion.
        Case {
            name: "shadow-offset-spread",
            width: 512,
            height: 256,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(128.0, 48.0, 96.0, 96.0, 0xECEDEE)
                    .rounded(16.0)
                    .shadowed(Drop {
                        dx: 14.0,
                        dy: 12.0,
                        blur: 4.0,
                        spread: 6.0,
                        colour: 0x000000,
                        alpha: 1.0,
                    }),
            ],
        },
        // An inner shadow. Unlike the drop quads, the inner layer composites
        // over the fill **in the shader, in sRGB values**, which is the same
        // space Chrome uses, so a strong translucent black is honest here.
        // One rect, at a modest radius: the measured residual against Chrome
        // is the analytic corner approximation, which grows with radius, so
        // the aggressive radius-24 spread-and-offset shape is pinned by
        // value in `tests/golden.rs` instead of hiding behind the bar here.
        Case {
            name: "shadow-inset",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 96.0, 96.0, 0xECEDEE)
                    .rounded(12.0)
                    .inset_shadowed(Drop {
                        dx: 0.0,
                        dy: 6.0,
                        blur: 12.0,
                        spread: 0.0,
                        colour: 0x000000,
                        alpha: 0.5,
                    }),
            ],
        },
        // A rotated, filled, bordered rect against Chrome's transform render
        // of the same. The pivot convention, the direction of positive and the
        // border staying inside the turned edge are all only checkable here:
        // a unit test asserts the matrix we chose, this asserts it is also the
        // matrix the browser meant.
        Case {
            name: "rotated",
            width: 256,
            height: 256,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(80.0, 80.0, 96.0, 96.0, 0x2563EB)
                    .bordered(4.0, 0x17C964)
                    .rotated(30.0),
            ],
        },
        // **The blur cases.** The canvas blurs premultiplied encoded sRGB,
        // the space a browser runs CSS filters in, so the *blur itself* is
        // diffable; what is not is a translucent result composited over the
        // frame, because our target blends in linear light where Chrome
        // blends encoded bytes (the same recorded split the blend and
        // opacity pins document). So the Chrome-diffed cases keep every
        // composite at alpha 0 or 1 — opaque blurred content, a glass pane
        // with no fill — and the translucent falloff band is pinned by
        // value in `tests/blur_pins.rs` with the exact kernel math.
        //
        // The sigma convention is under test as much as the kernel:
        // `filter: blur()`'s parameter is a standard deviation (unlike
        // box-shadow's radius, which is twice one), and a halving on either
        // side moves the blurred seam's whole profile.
        //
        // A layer blur over opaque content: a conic gradient's hard seam,
        // blurred. The rect overhangs the frame by more than three sigma on
        // every side, so everything visible is alpha-one and the composite
        // is exact on both sides; what the diff compares is the kernel and
        // the sigma, written across the seam's transition band. Sigma 8 is
        // the LOD rule's full-resolution ceiling (k = 1).
        Case {
            name: "blur-layer",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(-32.0, -32.0, 320.0, 192.0, 0xFFFFFF)
                    .with_gradient(Gradient::two(
                        Shape::Conic { from: 45.0 },
                        0x2563EB,
                        0xF5A524,
                    ))
                    .blurred(8.0),
            ],
        },
        // The same seam past the LOD threshold: sigma 12 renders the region
        // at half resolution (k = 2) and blurs 6 there, against Chrome's
        // full-resolution Gaussian. This is the case that measures what the
        // documented downsample rule actually costs.
        Case {
            name: "blur-layer-lod",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(-48.0, -48.0, 352.0, 224.0, 0xFFFFFF)
                    .with_gradient(Gradient::two(
                        Shape::Conic { from: 45.0 },
                        0x2563EB,
                        0xF5A524,
                    ))
                    .blurred(12.0),
            ],
        },
        // A backdrop blur: a frosted pane with **no fill of its own** over
        // hard-edged artwork. Three constructions keep the diff honest:
        // the green plate covers the pane's whole sample region (its rect
        // plus three sigma), so the patch comes out opaque and replaces
        // rather than blends, staying out of the linear-versus-encoded
        // split; the bars sit more than three sigma inside the pane's
        // edges, because Chromium clips the backdrop image to the element
        // box and clamps its edges (the spec says the infinite backdrop)
        // and keeping the backdrop uniform where that clamp bites makes
        // the artifact moot; and the pane has rounded corners, so the
        // mask's clip against the blurred patch is under test too. The
        // glassy translucent-fill form real documents use is pinned by
        // value in `blur_pins.rs`.
        Case {
            name: "blur-backdrop",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(8.0, 0.0, 240.0, 128.0, 0x17C964),
                Rect::solid(96.0, 44.0, 24.0, 40.0, 0x7828C8),
                Rect::solid(144.0, 44.0, 24.0, 40.0, 0x11181C),
                Rect::solid(48.0, 24.0, 160.0, 80.0, 0xFFFFFF)
                    .rounded(12.0)
                    .faded(0.0)
                    .backdrop_blurred(4.0),
            ],
        },
        // **The gradient cases, one per kind, diffed against Chrome in the
        // very space the CSS declares (`in oklab`).** The midpoints are where
        // a wrong interpolation space is unmissable: sRGB-mixed and
        // oklab-mixed mids differ by tens of steps for these pairs, so the
        // diff tests the space as well as the geometry. The same mids are
        // pinned by value in `tests/gradient.rs`, browser-free.
        Case {
            name: "gradient-linear-side",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 224.0, 96.0, 0xFFFFFF).with_gradient(Gradient::two(
                    Shape::LinearTo {
                        side: "right",
                        angle: 90.0,
                    },
                    0x2563EB,
                    0x17C964,
                )),
            ],
        },
        // An explicit angle with three positioned stops: the angle
        // convention (0 up, clockwise), the gradient line's length and the
        // stop positions are all under test at once.
        Case {
            name: "gradient-linear-angle",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 224.0, 96.0, 0xFFFFFF).with_gradient(Gradient {
                    shape: Shape::Linear { angle: 45.0 },
                    stops: [(0xF5A524, 0.1), (0x7828C8, 0.5), (0x006FEE, 0.9)],
                    count: 3,
                    blend: LayerBlend::Normal,
                }),
            ],
        },
        // The default radial: a farthest-corner ellipse centred in the box.
        // A wrong radius convention (farthest side, a circle) changes where
        // every ring lands.
        Case {
            name: "gradient-radial",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 224.0, 96.0, 0xFFFFFF).with_gradient(Gradient::two(
                    Shape::Radial,
                    0x17C964,
                    0x11181C,
                )),
            ],
        },
        // Conic from 45 degrees. The seam where the sweep closes is the one
        // place the two rasterisers legitimately disagree by a pixel, and it
        // is a line, well inside the differing-pixel budget.
        Case {
            name: "gradient-conic",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 224.0, 96.0, 0xFFFFFF).with_gradient(Gradient::two(
                    Shape::Conic { from: 45.0 },
                    0x2563EB,
                    0xF5A524,
                )),
            ],
        },
        // background-blend-mode between the solid fill and the gradient, at
        // mid values on both layers: this is the case that proves the blend
        // runs in the space Chrome runs it in (encoded sRGB), because mid
        // values are exactly where a wrong space shows.
        Case {
            name: "gradient-blend",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 224.0, 96.0, 0x808080).with_gradient(
                    Gradient::two(
                        Shape::LinearTo {
                            side: "right",
                            angle: 90.0,
                        },
                        0x2563EB,
                        0xF31260,
                    )
                    .blended(LayerBlend::Multiply),
                ),
            ],
        },
        // **The image-fill cases, one per fit mode, against Chrome's own
        // background-size arithmetic.** The pixels are the shared ramp
        // (`crate::test_image`): the canvas samples the uploaded copy, the
        // twin a data URI of the same bytes, so the diff compares the fit,
        // position, tile and flip arithmetic rather than a codec. The 64x48
        // natural size never divides the 120x96 box evenly, so a swapped
        // axis or an off-by-one scale moves whole marker blocks.
        //
        // Fill: stretched to the box, both axes, aspect gone.
        Case {
            name: "image-fill",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 120.0, 96.0, 0xECEDEE)
                    .with_image(Img::fitted(canvas::Fit::Fill)),
            ],
        },
        // Contain: 64x48 into 120x96 scales by 1.875 to 120x90, letterboxed
        // three pixels top and bottom, where the node's own fill must show.
        Case {
            name: "image-contain",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 120.0, 96.0, 0x2563EB)
                    .with_image(Img::fitted(canvas::Fit::Contain)),
            ],
        },
        // Cover: the same box scales by 2 to 128x96 and crops four pixels
        // off each horizontal end.
        Case {
            name: "image-cover",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 120.0, 96.0, 0xECEDEE)
                    .with_image(Img::fitted(canvas::Fit::Cover)),
            ],
        },
        // None: the natural 64x48, centred in the box, fill around it.
        Case {
            name: "image-none",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 120.0, 96.0, 0x17C964)
                    .with_image(Img::fitted(canvas::Fit::None)),
            ],
        },
        // Scale-down, both halves of its min(), at an off-centre position:
        // in the large box it is `none` (natural size, parked bottom-right);
        // in the 40x24 box it is `contain` (halved to 32x24, flush right).
        Case {
            name: "image-scale-down",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 120.0, 96.0, 0xECEDEE)
                    .with_image(Img::fitted(canvas::Fit::ScaleDown).at(1.0, 1.0)),
                Rect::solid(160.0, 16.0, 40.0, 24.0, 0xF5A524)
                    .with_image(Img::fitted(canvas::Fit::ScaleDown).at(1.0, 1.0)),
            ],
        },
        // Tile: the natural size repeated from the top-left corner, with
        // partial tiles cut at the right and bottom edges.
        Case {
            name: "image-tile",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(16.0, 16.0, 224.0, 96.0, 0xFFFFFF)
                    .with_image(Img::fitted(canvas::Fit::None).at(0.0, 0.0).tiled()),
            ],
        },
        // The flips, on an image whose four corners are four different
        // colours: each mirror moves two marker blocks, so a flip that did
        // nothing (or flipped the wrong axis) is a solid block of the wrong
        // colour, never a subtle shift. Fill fit, so the gradient ramp
        // mirrors too.
        Case {
            name: "image-flip",
            width: 256,
            height: 128,
            background: 0xFFFFFF,
            rects: vec![
                Rect::solid(8.0, 16.0, 72.0, 56.0, 0xECEDEE)
                    .with_image(Img::fitted(canvas::Fit::Fill))
                    .flipped(true, false),
                Rect::solid(96.0, 16.0, 72.0, 56.0, 0xECEDEE)
                    .with_image(Img::fitted(canvas::Fit::Fill))
                    .flipped(false, true),
                Rect::solid(176.0, 16.0, 72.0, 56.0, 0xECEDEE)
                    .with_image(Img::fitted(canvas::Fit::Fill))
                    .flipped(true, true),
            ],
        },
    ]
}

/// A line of text, as a scene and as the atlas it needs.
///
/// **Our own render, not a comparison with Chrome.** Every other case here is
/// pixel-diffed against a browser, which is the rule for the exact path. Glyph
/// coverage cannot be: hinting, gamma and subpixel positioning differ by
/// rasterizer, and a tolerance loose enough to let text through would be loose
/// enough to let a wrong colour through too. What *can* be compared with a
/// browser is where the text sits and how wide it is, which is measurement,
/// and that is checked in `crates/client`.
///
/// So this is a stability golden: it catches the rasterizer silently changing,
/// which is the risk a committed reference is actually for.
#[must_use]
pub fn text_case() -> (Scene, typeset::atlas::Atlas, u32, u32) {
    const SIZE: f32 = 32.0;
    const AT: (f32, f32) = (12.0, 48.0);

    let mut atlas = typeset::atlas::Atlas::new();
    let mut scene = Scene::new();
    let font = typeset::face_of(typeset::Face::Regular).expect("the face parses");
    let cmap = font.cmap().expect("a cmap");

    let mut pen = AT.0;
    for ch in "Handgloves".chars() {
        let Some(gid) = cmap.map_codepoint(ch as u32) else {
            continue;
        };
        if let Some(p) = atlas.glyph(typeset::Face::Regular, SIZE, gid.0) {
            scene.push(Node {
                rect: [pen + p.left, AT.1 - p.top, p.size[0], p.size[1]],
                radii: [0.0; 4],
                angle: 0.0,
                fill: srgb_to_rgba(0x11181C),
                gradient: None,
                border_widths: [0.0; 4],
                border: [0.0; 4],
                clip: None,
                glyph: Some(p.uv),
                blend: Blend::Normal,
                shadow: canvas::Shadow::None,
                ..Node::default()
            });
        }
        pen += font.advance_width(gid, Some(SIZE), &[]).unwrap_or(0.0);
    }
    (scene, atlas, 256, 64)
}
