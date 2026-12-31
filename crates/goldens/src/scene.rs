//! The scenes under test, and their HTML twins.
//!
//! **One description, two renderers.** A golden test is only worth anything if
//! both sides are drawing the same thing, so a case is written once as
//! [`Case`] and both the canvas scene and the HTML are derived from it. Writing
//! the HTML by hand beside the scene would make a mismatch between them
//! indistinguishable from a rendering bug — which is the failure this whole
//! file exists to avoid.

use canvas::{Blend, LayerBlend, Node, Scene};

/// A gradient's shape, in the terms both renderers understand.
#[derive(Clone, Copy, Debug)]
pub enum Shape {
    /// An explicit angle, CSS degrees: `linear-gradient(45deg in oklab, ...)`.
    Linear { angle: f32 },
    /// A side keyword: the twin says `to right` so Chrome parses its own
    /// keyword, while the canvas gets the side's exact angle.
    LinearTo { side: &'static str, angle: f32 },
    /// `radial-gradient(in oklab, ...)`: the CSS default, farthest-corner
    /// centred.
    Radial,
    /// `conic-gradient(from <deg> in oklab, ...)`.
    Conic { from: f32 },
}

/// A gradient fill: shape, two or three stops, and the blend against the
/// solid fill under it.
///
/// **The twin declares `in oklab` explicitly**, which is also what Tailwind
/// v4 emits for every gradient utility, so the diff compares the same
/// interpolation space on both sides rather than whatever a browser default
/// happens to be.
#[derive(Clone, Copy, Debug)]
pub struct Gradient {
    pub shape: Shape,
    /// `(colour, position 0..=1)`; only the first `count` are read.
    pub stops: [(u32, f32); 3],
    pub count: u32,
    /// CSS `background-blend-mode` between the fill colour and this layer.
    pub blend: LayerBlend,
}

impl Gradient {
    #[must_use]
    pub const fn two(shape: Shape, from: u32, to: u32) -> Self {
        Self {
            shape,
            stops: [(from, 0.0), (to, 1.0), (0, 0.0)],
            count: 2,
            blend: LayerBlend::Normal,
        }
    }

    #[must_use]
    pub const fn blended(mut self, blend: LayerBlend) -> Self {
        self.blend = blend;
        self
    }

    /// This gradient as the canvas paint. Angles become radians here; the
    /// reference stays in the degrees CSS writes.
    #[must_use]
    pub fn paint(&self) -> canvas::Gradient {
        let kind = match self.shape {
            Shape::Linear { angle } | Shape::LinearTo { angle, .. } => {
                canvas::GradientKind::Linear {
                    angle: angle.to_radians(),
                }
            }
            Shape::Radial => canvas::GradientKind::Radial,
            Shape::Conic { from } => canvas::GradientKind::Conic {
                from: from.to_radians(),
            },
        };
        canvas::Gradient {
            kind,
            stops: self.stops.map(|(colour, _)| srgb_to_rgba(colour)),
            positions: self.stops.map(|(_, position)| position),
            count: self.count,
            blend: self.blend,
            opacity: 1.0,
        }
    }

    /// The same gradient as the CSS the twin declares.
    #[must_use]
    pub fn css(&self) -> String {
        let stops = self
            .stops
            .iter()
            .take(self.count as usize)
            .map(|(colour, position)| format!("{} {}%", hex(*colour), position * 100.0))
            .collect::<Vec<_>>()
            .join(", ");
        match self.shape {
            Shape::Linear { angle } => format!("linear-gradient({angle}deg in oklab, {stops})"),
            Shape::LinearTo { side, .. } => {
                format!("linear-gradient(to {side} in oklab, {stops})")
            }
            Shape::Radial => format!("radial-gradient(in oklab, {stops})"),
            Shape::Conic { from } => format!("conic-gradient(from {from}deg in oklab, {stops})"),
        }
    }
}

/// The CSS `background-blend-mode` keyword for each layer blend.
#[must_use]
pub const fn css_layer_blend(blend: LayerBlend) -> &'static str {
    match blend {
        LayerBlend::Normal => "normal",
        LayerBlend::Multiply => "multiply",
        LayerBlend::Screen => "screen",
        LayerBlend::Overlay => "overlay",
        LayerBlend::Darken => "darken",
        LayerBlend::Lighten => "lighten",
        LayerBlend::ColorDodge => "color-dodge",
        LayerBlend::ColorBurn => "color-burn",
        LayerBlend::HardLight => "hard-light",
        LayerBlend::SoftLight => "soft-light",
        LayerBlend::Difference => "difference",
        LayerBlend::Exclusion => "exclusion",
        LayerBlend::Hue => "hue",
        LayerBlend::Saturation => "saturation",
        LayerBlend::Color => "color",
        LayerBlend::Luminosity => "luminosity",
    }
}

/// One rectangle, in the terms both renderers understand.
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Corner radii: top-left, top-right, bottom-right, bottom-left, the
    /// order CSS's shorthand and `canvas::Node::radii` share.
    pub radii: [f32; 4],
    /// Rotation about the rect's own centre, degrees, as CSS writes it.
    pub angle: f32,
    /// sRGB, as a designer writes it.
    pub fill: u32,
    /// A gradient layered over the fill, CSS background-image over
    /// background-color.
    pub gradient: Option<Gradient>,
    pub border_widths: [f32; 4],
    pub border: u32,
    /// The rectangle this one is cut to, `[x0, y0, x1, y1]`, when an
    /// overflow-hidden ancestor clips it.
    pub clip: Option<[f32; 4]>,
    /// How this rect composites, CSS `mix-blend-mode` on the browser side.
    pub blend: Blend,
}

impl Rect {
    #[must_use]
    pub const fn solid(x: f32, y: f32, w: f32, h: f32, fill: u32) -> Self {
        Self {
            x,
            y,
            w,
            h,
            radii: [0.0; 4],
            angle: 0.0,
            fill,
            gradient: None,
            border_widths: [0.0; 4],
            border: 0,
            clip: None,
            blend: Blend::Normal,
        }
    }

    #[must_use]
    pub const fn rounded(mut self, radius: f32) -> Self {
        self.radii = [radius; 4];
        self
    }

    /// One radius per corner: top-left, top-right, bottom-right, bottom-left.
    #[must_use]
    pub const fn corners(mut self, radii: [f32; 4]) -> Self {
        self.radii = radii;
        self
    }

    #[must_use]
    pub const fn bordered(mut self, width: f32, colour: u32) -> Self {
        self.border_widths = [width; 4];
        self.border = colour;
        self
    }

    /// One width per side: top, right, bottom, left, CSS order.
    #[must_use]
    pub const fn bordered_sides(mut self, widths: [f32; 4], colour: u32) -> Self {
        self.border_widths = widths;
        self.border = colour;
        self
    }

    /// A gradient over the fill. The twin layers it as background-image.
    #[must_use]
    pub const fn with_gradient(mut self, gradient: Gradient) -> Self {
        self.gradient = Some(gradient);
        self
    }

    /// Cut to a rectangle, the way an `overflow-hidden` ancestor would.
    #[must_use]
    pub const fn clipped_to(mut self, x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        self.clip = Some([x0, y0, x1, y1]);
        self
    }

    #[must_use]
    pub const fn rotated(mut self, degrees: f32) -> Self {
        self.angle = degrees;
        self
    }

    /// Composite with a blend mode instead of plain source-over.
    #[must_use]
    pub const fn blended(mut self, blend: Blend) -> Self {
        self.blend = blend;
        self
    }
}

/// The CSS `mix-blend-mode` keyword for each renderable mode.
#[must_use]
pub const fn css_blend(blend: Blend) -> &'static str {
    match blend {
        Blend::Normal => "normal",
        Blend::Multiply => "multiply",
        Blend::Screen => "screen",
        Blend::Plus => "plus-lighter",
    }
}

/// A named case: a background and some rectangles.
#[derive(Debug)]
pub struct Case {
    pub name: &'static str,
    pub width: u32,
    pub height: u32,
    pub background: u32,
    pub rects: Vec<Rect>,
}

impl Case {
    /// The canvas scene for this case.
    #[must_use]
    pub fn scene(&self) -> Scene {
        let mut scene = Scene::new();
        for r in &self.rects {
            scene.push(Node {
                rect: [r.x, r.y, r.w, r.h],
                radii: r.radii,
                angle: r.angle.to_radians(),
                fill: srgb_to_rgba(r.fill),
                gradient: r.gradient.map(|g| g.paint()),
                border_widths: r.border_widths,
                border: srgb_to_rgba(r.border),
                clip: r.clip,
                glyph: None,
                blend: r.blend,
            });
        }
        scene
    }

    /// The same case as a page a browser can draw.
    ///
    /// Absolutely positioned divs: no layout engine involved on either side, so
    /// a disagreement is about *painting* — colour, geometry, corners — which
    /// is what the exact path promises to match.
    #[must_use]
    pub fn html(&self) -> String {
        let mut body = String::new();
        for r in &self.rects {
            let [bt, br, bb, bl] = r.border_widths;
            let border = if bt > 0.0 || br > 0.0 || bb > 0.0 || bl > 0.0 {
                format!(
                    "border-style:solid;border-color:{};border-width:{bt}px {br}px {bb}px {bl}px;box-sizing:border-box;",
                    hex(r.border)
                )
            } else {
                String::new()
            };
            // CSS rotates about the border box's centre by default, which is
            // exactly the pivot the canvas uses, so the two stay one case.
            let transform = if r.angle == 0.0 {
                String::new()
            } else {
                format!("transform:rotate({}deg);", r.angle)
            };
            // mix-blend-mode only where it is not the default, so every
            // other case's HTML stays byte-identical to what it was.
            let blend = match r.blend {
                Blend::Normal => String::new(),
                other => format!("mix-blend-mode:{};", css_blend(other)),
            };
            // The background: the solid colour, with a gradient image layered
            // over it and the layer blend between them when the rect has
            // one, which is exactly the structure the shader composites.
            let background = match r.gradient {
                None => format!("background:{};", hex(r.fill)),
                Some(g) => format!(
                    "background-color:{};background-image:{};background-blend-mode:{};",
                    hex(r.fill),
                    g.css(),
                    css_layer_blend(g.blend),
                ),
            };
            // A clipped rect nests inside an overflow:hidden wrapper at the
            // clip rect, repositioned relative to it: exactly the structure
            // the canvas's flatten derived the clip from.
            let div = format!(
                "<div style=\"position:absolute;left:{}px;top:{}px;width:{}px;height:{}px;\
                 {background}border-radius:{}px {}px {}px {}px;{border}{transform}{blend}\"></div>",
                r.clip.map_or(r.x, |c| r.x - c[0]),
                r.clip.map_or(r.y, |c| r.y - c[1]),
                r.w,
                r.h,
                r.radii[0],
                r.radii[1],
                r.radii[2],
                r.radii[3],
            );
            match r.clip {
                Some([x0, y0, x1, y1]) => body.push_str(&format!(
                    "<div style=\"position:absolute;left:{x0}px;top:{y0}px;width:{}px;\
                     height:{}px;overflow:hidden;\">{div}</div>",
                    x1 - x0,
                    y1 - y0,
                )),
                None => body.push_str(&div),
            }
        }
        format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><style>\
             html,body{{margin:0;padding:0;}}\
             body{{width:{w}px;height:{h}px;background:{bg};overflow:hidden;}}\
             </style></head><body>{body}</body></html>",
            w = self.width,
            h = self.height,
            bg = hex(self.background),
        )
    }
}

/// `0xRRGGBB` as a CSS hex string.
#[must_use]
pub fn hex(colour: u32) -> String {
    format!("#{:06X}", colour & 0x00FF_FFFF)
}

/// `0xRRGGBB` as straight sRGB floats, which is what a canvas fill is (D-065).
#[must_use]
pub fn srgb_to_rgba(colour: u32) -> [f32; 4] {
    [
        ((colour >> 16) & 0xFF) as f32 / 255.0,
        ((colour >> 8) & 0xFF) as f32 / 255.0,
        (colour & 0xFF) as f32 / 255.0,
        1.0,
    ]
}

/// The cases every golden run covers.
///
/// Deliberately small and deliberately flat-coloured. A flat fill is where a
/// colour-space bug is unmissable and an antialiasing difference is absent, so
/// a failure means what it says.
#[must_use]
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
            });
        }
        pen += font.advance_width(gid, Some(SIZE), &[]).unwrap_or(0.0);
    }
    (scene, atlas, 256, 64)
}
