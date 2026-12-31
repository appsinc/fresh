//! The scenes under test, and their HTML twins.
//!
//! **One description, two renderers.** A golden test is only worth anything if
//! both sides are drawing the same thing, so a case is written once as
//! [`Case`] and both the canvas scene and the HTML are derived from it. Writing
//! the HTML by hand beside the scene would make a mismatch between them
//! indistinguishable from a rendering bug — which is the failure this whole
//! file exists to avoid.

use canvas::{Blend, Node, Scene};

/// One shadow, in the terms both renderers understand: CSS `box-shadow`
/// lengths plus a colour and its alpha. Whether it is outer or inset is the
/// field it sits in on [`Rect`].
#[derive(Clone, Copy, Debug)]
pub struct Drop {
    pub dx: f32,
    pub dy: f32,
    pub blur: f32,
    pub spread: f32,
    /// sRGB, as a designer writes it.
    pub colour: u32,
    pub alpha: f32,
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
    pub border_widths: [f32; 4],
    pub border: u32,
    /// The rectangle this one is cut to, `[x0, y0, x1, y1]`, when an
    /// overflow-hidden ancestor clips it.
    pub clip: Option<[f32; 4]>,
    /// How this rect composites, CSS `mix-blend-mode` on the browser side.
    pub blend: Blend,
    /// An outer `box-shadow`, drawn as its own quad under the rect.
    pub shadow: Option<Drop>,
    /// An `inset` shadow, shaded on the rect's own fragment.
    pub inset: Option<Drop>,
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
            border_widths: [0.0; 4],
            border: 0,
            clip: None,
            blend: Blend::Normal,
            shadow: None,
            inset: None,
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

    /// Cast an outer box shadow.
    #[must_use]
    pub const fn shadowed(mut self, shadow: Drop) -> Self {
        self.shadow = Some(shadow);
        self
    }

    /// Shade an inset shadow.
    #[must_use]
    pub const fn inset_shadowed(mut self, inset: Drop) -> Self {
        self.inset = Some(inset);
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
            // The shadow quad goes first, exactly as the desktop flatten
            // emits it: under its rect, over everything painted earlier,
            // built by the same constructor so the two cannot disagree.
            if let Some(shadow) = r.shadow {
                scene.push(canvas::shadow::quad(
                    [r.x, r.y, r.w, r.h],
                    r.radii,
                    r.angle.to_radians(),
                    [shadow.dx, shadow.dy],
                    shadow.blur,
                    shadow.spread,
                    rgba_with(shadow.colour, shadow.alpha),
                    r.clip,
                ));
            }
            scene.push(Node {
                rect: [r.x, r.y, r.w, r.h],
                radii: r.radii,
                angle: r.angle.to_radians(),
                fill: srgb_to_rgba(r.fill),
                border_widths: r.border_widths,
                border: srgb_to_rgba(r.border),
                clip: r.clip,
                glyph: None,
                blend: r.blend,
                shadow: r.inset.map_or(canvas::Shadow::None, |inset| {
                    canvas::Shadow::Inner([
                        canvas::InnerShadow {
                            offset: [inset.dx, inset.dy],
                            sigma: canvas::shadow::sigma(inset.blur),
                            spread: inset.spread,
                            colour: rgba_with(inset.colour, inset.alpha),
                        },
                        canvas::InnerShadow::NONE,
                    ])
                }),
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
            // box-shadow only where a shadow exists, for the same reason.
            // Outer first, inset after it, matching the scene's emission.
            let shadow = match (r.shadow, r.inset) {
                (None, None) => String::new(),
                (outer, inset) => {
                    let mut layers = Vec::new();
                    if let Some(d) = outer {
                        layers.push(css_shadow(&d, false));
                    }
                    if let Some(d) = inset {
                        layers.push(css_shadow(&d, true));
                    }
                    format!("box-shadow:{};", layers.join(", "))
                }
            };
            // A clipped rect nests inside an overflow:hidden wrapper at the
            // clip rect, repositioned relative to it: exactly the structure
            // the canvas's flatten derived the clip from.
            let div = format!(
                "<div style=\"position:absolute;left:{}px;top:{}px;width:{}px;height:{}px;\
                 background:{};border-radius:{}px {}px {}px {}px;{border}{transform}{blend}{shadow}\"></div>",
                r.clip.map_or(r.x, |c| r.x - c[0]),
                r.clip.map_or(r.y, |c| r.y - c[1]),
                r.w,
                r.h,
                hex(r.fill),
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

/// One shadow as CSS writes it, with the colour in `rgba()` so the alpha
/// survives the trip.
fn css_shadow(d: &Drop, inset: bool) -> String {
    format!(
        "{}{}px {}px {}px {}px rgba({}, {}, {}, {})",
        if inset { "inset " } else { "" },
        d.dx,
        d.dy,
        d.blur,
        d.spread,
        (d.colour >> 16) & 0xFF,
        (d.colour >> 8) & 0xFF,
        d.colour & 0xFF,
        d.alpha,
    )
}

/// `0xRRGGBB` plus an explicit alpha, as straight sRGB floats.
#[must_use]
pub fn rgba_with(colour: u32, alpha: f32) -> [f32; 4] {
    let mut out = srgb_to_rgba(colour);
    out[3] = alpha;
    out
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
                border_widths: [0.0; 4],
                border: [0.0; 4],
                clip: None,
                glyph: Some(p.uv),
                blend: Blend::Normal,
                shadow: canvas::Shadow::None,
            });
        }
        pen += font.advance_width(gid, Some(SIZE), &[]).unwrap_or(0.0);
    }
    (scene, atlas, 256, 64)
}
