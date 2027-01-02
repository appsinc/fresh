//! The scenes under test, and their HTML twins.
//!
//! **One description, two renderers.** A golden test is only worth anything if
//! both sides are drawing the same thing, so a case is written once as
//! [`Case`] and both the canvas scene and the HTML are derived from it. Writing
//! the HTML by hand beside the scene would make a mismatch between them
//! indistinguishable from a rendering bug — which is the failure this whole
//! file exists to avoid.

use canvas::{Blend, LayerBlend, Node, Scene};

pub use crate::cases::{cases, text_case};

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

/// An image fill, in the terms both renderers understand. The pixels are
/// always [`crate::test_image`]'s ramp: the canvas samples the uploaded
/// copy, the twin a data URI of the same bytes, so what the diff compares
/// is the fit, position, tile and flip arithmetic rather than a codec.
#[derive(Clone, Copy, Debug)]
pub struct Img {
    pub fit: canvas::Fit,
    /// CSS `background-position` fractions, the same pair the canvas takes.
    pub position: [f32; 2],
    pub tile: bool,
}

impl Img {
    #[must_use]
    pub const fn fitted(fit: canvas::Fit) -> Self {
        Self {
            fit,
            position: [0.5, 0.5],
            tile: false,
        }
    }

    /// Position the image at these fractions.
    #[must_use]
    pub const fn at(mut self, x: f32, y: f32) -> Self {
        self.position = [x, y];
        self
    }

    /// Tile the scaled image across the box.
    #[must_use]
    pub const fn tiled(mut self) -> Self {
        self.tile = true;
        self
    }

    /// The CSS `background-size` this fit means. `scale-down` has no
    /// background keyword, so the twin computes it the way the shader does:
    /// natural when it fits the box, contain when it does not.
    #[must_use]
    pub fn css_size(&self, w: f32, h: f32) -> &'static str {
        match self.fit {
            canvas::Fit::Fill => "100% 100%",
            canvas::Fit::Contain => "contain",
            canvas::Fit::Cover => "cover",
            canvas::Fit::None => "auto",
            canvas::Fit::ScaleDown => {
                let fits =
                    crate::test_image::WIDTH as f32 <= w && crate::test_image::HEIGHT as f32 <= h;
                if fits { "auto" } else { "contain" }
            }
        }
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
    /// The fill's alpha, 1.0 unless [`Rect::faded`] lowered it: the glass
    /// a backdrop blur sits behind is translucent by definition.
    pub fill_alpha: f32,
    /// A gradient layered over the fill, CSS background-image over
    /// background-color.
    pub gradient: Option<Gradient>,
    /// An image layered over the fill, the other thing a background-image
    /// can be. The cases never set both; the scene gives the image
    /// precedence the way the canvas does.
    pub image: Option<Img>,
    /// Mirror the content about its own centre, x then y: the twin writes
    /// `scaleX(-1)` / `scaleY(-1)`.
    pub flip: [bool; 2],
    pub border_widths: [f32; 4],
    pub border: u32,
    /// How the border's line is drawn; the twin writes the same keyword.
    pub border_style: canvas::StrokeStyle,
    /// The rectangle this one is cut to, `[x0, y0, x1, y1]`, when an
    /// overflow-hidden ancestor clips it.
    pub clip: Option<[f32; 4]>,
    /// How this rect composites, CSS `mix-blend-mode` on the browser side.
    pub blend: Blend,
    /// An outer `box-shadow`, drawn as its own quad under the rect.
    pub shadow: Option<Drop>,
    /// An `inset` shadow, shaded on the rect's own fragment.
    pub inset: Option<Drop>,
    /// A layer blur, CSS `filter: blur(<px>)`. The value is the standard
    /// deviation, CSS's own convention for filters.
    pub blur: Option<f32>,
    /// A backdrop blur, CSS `backdrop-filter: blur(<px>)`.
    pub backdrop_blur: Option<f32>,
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
            fill_alpha: 1.0,
            gradient: None,
            image: None,
            flip: [false; 2],
            border_widths: [0.0; 4],
            border: 0,
            border_style: canvas::StrokeStyle::Solid,
            clip: None,
            blend: Blend::Normal,
            shadow: None,
            inset: None,
            blur: None,
            backdrop_blur: None,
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

    /// An image over the fill. The twin layers it as background-image.
    #[must_use]
    pub const fn with_image(mut self, image: Img) -> Self {
        self.image = Some(image);
        self
    }

    /// Mirror about the centre: x axis, y axis, or both.
    #[must_use]
    pub const fn flipped(mut self, x: bool, y: bool) -> Self {
        self.flip = [x, y];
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

    /// Dash the border, Chrome's measured pattern.
    #[must_use]
    pub const fn dashed(mut self) -> Self {
        self.border_style = canvas::StrokeStyle::Dashed;
        self
    }

    /// Dot the border: square dots, which is what Chrome paints.
    #[must_use]
    pub const fn dotted(mut self) -> Self {
        self.border_style = canvas::StrokeStyle::Dotted;
        self
    }

    /// Fade the fill: a translucent background colour.
    #[must_use]
    pub const fn faded(mut self, alpha: f32) -> Self {
        self.fill_alpha = alpha;
        self
    }

    /// Blur the rect's own painting, `filter: blur()`.
    #[must_use]
    pub const fn blurred(mut self, sigma: f32) -> Self {
        self.blur = Some(sigma);
        self
    }

    /// Blur what is painted beneath, `backdrop-filter: blur()`.
    #[must_use]
    pub const fn backdrop_blurred(mut self, sigma: f32) -> Self {
        self.backdrop_blur = Some(sigma);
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
    /// How far one channel may drift against Chrome for this case.
    ///
    /// The default is the suite's two rounding steps. The blur cases are
    /// smooth fields where every pixel is arithmetic rather than an edge,
    /// and the three renderers involved (Metal, llvmpipe, Chrome) round a
    /// separable Gaussian a few steps apart across the whole falloff; 8 is
    /// far below the 0x40 a real colour bug moves a channel.
    #[must_use]
    pub fn channel_tolerance(&self) -> u8 {
        if self.name.starts_with("blur-") { 8 } else { 2 }
    }

    /// Whether any rect carries an image fill, so the harness knows to
    /// upload [`crate::test_image`] before rendering.
    #[must_use]
    pub fn has_images(&self) -> bool {
        self.rects.iter().any(|r| r.image.is_some())
    }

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
                fill: rgba_with(r.fill, r.fill_alpha),
                blur: r.blur,
                backdrop_blur: r.backdrop_blur,
                image: r.image.map(|img| canvas::ImageFill {
                    key: canvas::ImageKey::of(crate::test_image::NAME),
                    fit: img.fit,
                    position: img.position,
                    tile: img.tile,
                    opacity: 1.0,
                }),
                flip: r.flip,
                gradient: r.gradient.map(|g| g.paint()),
                border_widths: r.border_widths,
                border: srgb_to_rgba(r.border),
                stroke_style: r.border_style,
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
                ..Node::default()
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
                let style = match r.border_style {
                    canvas::StrokeStyle::Solid => "solid",
                    canvas::StrokeStyle::Dashed => "dashed",
                    canvas::StrokeStyle::Dotted => "dotted",
                };
                format!(
                    "border-style:{style};border-color:{};border-width:{bt}px {br}px {bb}px {bl}px;box-sizing:border-box;",
                    hex(r.border)
                )
            } else {
                String::new()
            };
            // CSS rotates about the border box's centre by default, which is
            // exactly the pivot the canvas uses, so the two stay one case.
            // Flips write after the rotation: a CSS transform list applies
            // right to left, so `rotate(a) scaleX(-1)` mirrors first and
            // turns second, the same order the shader composes (its flip is
            // in the unrotated local frame).
            let mut turns = Vec::new();
            if r.angle != 0.0 {
                turns.push(format!("rotate({}deg)", r.angle));
            }
            if r.flip[0] {
                turns.push("scaleX(-1)".to_owned());
            }
            if r.flip[1] {
                turns.push("scaleY(-1)".to_owned());
            }
            let transform = if turns.is_empty() {
                String::new()
            } else {
                format!("transform:{};", turns.join(" "))
            };
            // mix-blend-mode only where it is not the default, so every
            // other case's HTML stays byte-identical to what it was.
            let blend = match r.blend {
                Blend::Normal => String::new(),
                other => format!("mix-blend-mode:{};", css_blend(other)),
            };
            // The background: the solid colour, with a gradient or image
            // layered over it when the rect has one, which is exactly the
            // structure the shader composites. The image's size, position
            // and repeat are the properties whose arithmetic the shader
            // reimplements, so the twin states all three explicitly.
            let background = match (r.image, r.gradient) {
                (Some(img), _) => format!(
                    "background-color:{};background-image:url({});\
                     background-size:{};background-position:{}% {}%;\
                     background-repeat:{};",
                    hex(r.fill),
                    crate::test_image::data_uri(),
                    img.css_size(r.w, r.h),
                    img.position[0] * 100.0,
                    img.position[1] * 100.0,
                    if img.tile { "repeat" } else { "no-repeat" },
                ),
                (None, None) if r.fill_alpha < 1.0 => format!(
                    "background:rgba({}, {}, {}, {});",
                    (r.fill >> 16) & 0xFF,
                    (r.fill >> 8) & 0xFF,
                    r.fill & 0xFF,
                    r.fill_alpha,
                ),
                (None, None) => format!("background:{};", hex(r.fill)),
                (None, Some(g)) => format!(
                    "background-color:{};background-image:{};background-blend-mode:{};",
                    hex(r.fill),
                    g.css(),
                    css_layer_blend(g.blend),
                ),
            };
            // The filters only where one exists, for the same reason. The
            // twin's parameter is the same standard deviation the canvas
            // takes, which is the convention under test.
            let filter = match (r.blur, r.backdrop_blur) {
                (None, None) => String::new(),
                (layer, backdrop) => {
                    let mut out = String::new();
                    if let Some(sigma) = layer {
                        out.push_str(&format!("filter:blur({sigma}px);"));
                    }
                    if let Some(sigma) = backdrop {
                        out.push_str(&format!("backdrop-filter:blur({sigma}px);"));
                    }
                    out
                }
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
                 {background}border-radius:{}px {}px {}px {}px;{border}{transform}{blend}{shadow}{filter}\"></div>",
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
