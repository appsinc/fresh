//! The scenes under test, and their HTML twins.
//!
//! **One description, two renderers.** A golden test is only worth anything if
//! both sides are drawing the same thing, so a case is written once as
//! [`Case`] and both the canvas scene and the HTML are derived from it. Writing
//! the HTML by hand beside the scene would make a mismatch between them
//! indistinguishable from a rendering bug — which is the failure this whole
//! file exists to avoid.

use canvas::{Node, Scene};

/// One rectangle, in the terms both renderers understand.
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    /// Rotation about the rect's own centre, degrees, as CSS writes it.
    pub angle: f32,
    /// sRGB, as a designer writes it.
    pub fill: u32,
    pub border_width: f32,
    pub border: u32,
}

impl Rect {
    #[must_use]
    pub const fn solid(x: f32, y: f32, w: f32, h: f32, fill: u32) -> Self {
        Self {
            x,
            y,
            w,
            h,
            radius: 0.0,
            angle: 0.0,
            fill,
            border_width: 0.0,
            border: 0,
        }
    }

    #[must_use]
    pub const fn rounded(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    #[must_use]
    pub const fn bordered(mut self, width: f32, colour: u32) -> Self {
        self.border_width = width;
        self.border = colour;
        self
    }

    #[must_use]
    pub const fn rotated(mut self, degrees: f32) -> Self {
        self.angle = degrees;
        self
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
                radius: r.radius,
                angle: r.angle.to_radians(),
                fill: srgb_to_rgba(r.fill),
                border_width: r.border_width,
                border: srgb_to_rgba(r.border),
                glyph: None,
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
            let border = if r.border_width > 0.0 {
                format!(
                    "border:{}px solid {};box-sizing:border-box;",
                    r.border_width,
                    hex(r.border)
                )
            } else {
                String::new()
            };
            // CSS rotates about the border box's centre by default, which is
            // exactly the pivot the canvas uses, so the two stay one case.
            let transform = if r.angle != 0.0 {
                format!("transform:rotate({}deg);", r.angle)
            } else {
                String::new()
            };
            body.push_str(&format!(
                "<div style=\"position:absolute;left:{}px;top:{}px;width:{}px;height:{}px;\
                 background:{};border-radius:{}px;{border}{transform}\"></div>",
                r.x,
                r.y,
                r.w,
                r.h,
                hex(r.fill),
                r.radius,
            ));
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
                radius: 0.0,
                angle: 0.0,
                fill: srgb_to_rgba(0x11181C),
                border_width: 0.0,
                border: [0.0; 4],
                glyph: Some(p.uv),
            });
        }
        pen += font.advance_width(gid, Some(SIZE), &[]).unwrap_or(0.0);
    }
    (scene, atlas, 256, 64)
}
