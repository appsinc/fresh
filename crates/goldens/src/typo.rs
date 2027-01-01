//! The typography cases: blocks flowed by `typeset::line`, as scenes.
//!
//! **The same arithmetic the canvas flatten uses.** `glyph_scene` maps
//! `typeset::line::flow`'s placed glyphs and rules into instance quads; this
//! builds the identical quads without a document or a rotation, so a golden
//! here is a golden for the flatten's typography, not for a parallel layout
//! that could drift from it.

use canvas::{Node, Scene};

use crate::scene::srgb_to_rgba;

/// One typography case: a text block in a box, and the canvas it paints on.
#[derive(Debug)]
pub struct TextCase {
    pub name: &'static str,
    /// The rendered canvas.
    pub width: u32,
    pub height: u32,
    pub text: &'static str,
    pub options: typeset::line::Options,
    /// The wrap width, usually the box width; `None` for nowrap.
    pub wrap: Option<f32>,
    /// Where the box's top-left sits on the canvas.
    pub at: [f32; 2],
    /// The box the block flows into.
    pub box_size: [f32; 2],
    pub align: typeset::line::Align,
    pub valign: typeset::line::VAlign,
    pub decorations: typeset::line::Decorations,
    /// sRGB ink.
    pub ink: u32,
}

impl TextCase {
    /// The flowed block, box-relative: what the value pins assert against.
    #[must_use]
    pub fn flow(&self) -> typeset::line::Flow {
        typeset::line::flow(
            self.text,
            &self.options,
            self.wrap,
            self.box_size[0],
            self.box_size[1],
            self.align,
            self.valign,
            self.decorations,
        )
    }

    /// The scene and the atlas it rasterised into.
    #[must_use]
    pub fn scene(&self) -> (Scene, typeset::atlas::Atlas) {
        let mut atlas = typeset::atlas::Atlas::new();
        let mut scene = Scene::new();
        let fill = srgb_to_rgba(self.ink);
        let flow = self.flow();
        let [x, y] = self.at;
        for glyph in &flow.glyphs {
            let Some(placed) = atlas.glyph(self.options.face, self.options.size, glyph.gid) else {
                continue;
            };
            scene.push(Node {
                rect: [
                    x + glyph.x + placed.left,
                    y + glyph.baseline - placed.top,
                    placed.size[0],
                    placed.size[1],
                ],
                fill,
                glyph: Some(placed.uv),
                ..Node::default()
            });
        }
        for rule in &flow.rules {
            scene.push(Node {
                rect: [x + rule.x, y + rule.y, rule.w, rule.h],
                fill,
                ..Node::default()
            });
        }
        (scene, atlas)
    }
}

/// The five cases 0044's golden task names. The wrapped pair differ by an
/// exact factor of two in every length, which is what the 2x pin asserts.
#[must_use]
pub fn cases() -> Vec<TextCase> {
    let base = typeset::line::Options::new(typeset::Face::Regular, 16.0);
    vec![
        TextCase {
            name: "typo-wrap-leading-1x",
            width: 244,
            height: 88,
            text: "The quick brown fox jumps over the lazy dog",
            options: typeset::line::Options {
                leading: Some(28.0),
                ..base
            },
            wrap: Some(220.0),
            at: [12.0, 8.0],
            box_size: [220.0, 72.0],
            align: typeset::line::Align::Left,
            valign: typeset::line::VAlign::Top,
            decorations: typeset::line::Decorations::default(),
            ink: 0x11181C,
        },
        TextCase {
            name: "typo-wrap-leading-2x",
            width: 488,
            height: 176,
            text: "The quick brown fox jumps over the lazy dog",
            options: typeset::line::Options {
                size: 32.0,
                leading: Some(56.0),
                ..base
            },
            wrap: Some(440.0),
            at: [24.0, 16.0],
            box_size: [440.0, 144.0],
            align: typeset::line::Align::Left,
            valign: typeset::line::VAlign::Top,
            decorations: typeset::line::Decorations::default(),
            ink: 0x11181C,
        },
        TextCase {
            name: "typo-tracking",
            width: 320,
            height: 48,
            text: "Tracking wide",
            options: typeset::line::Options {
                size: 20.0,
                tracking: 2.0,
                ..base
            },
            wrap: None,
            at: [12.0, 10.0],
            box_size: [296.0, 28.0],
            align: typeset::line::Align::Left,
            valign: typeset::line::VAlign::Top,
            decorations: typeset::line::Decorations::default(),
            ink: 0x11181C,
        },
        TextCase {
            name: "typo-decoration",
            width: 320,
            height: 48,
            text: "Strike and underline",
            options: typeset::line::Options { size: 20.0, ..base },
            wrap: None,
            at: [12.0, 10.0],
            box_size: [296.0, 28.0],
            align: typeset::line::Align::Left,
            valign: typeset::line::VAlign::Top,
            decorations: typeset::line::Decorations {
                underline: true,
                overline: false,
                strike: true,
            },
            ink: 0x11181C,
        },
        TextCase {
            name: "typo-truncate",
            width: 144,
            height: 40,
            text: "A label much too long for its box",
            options: typeset::line::Options {
                clamp: Some(1),
                ..base
            },
            wrap: None,
            at: [12.0, 10.0],
            box_size: [120.0, 20.0],
            align: typeset::line::Align::Left,
            valign: typeset::line::VAlign::Top,
            decorations: typeset::line::Decorations::default(),
            ink: 0x11181C,
        },
        // 0045's list markers: three numbered items, the second long enough
        // to wrap, so the hanging indent is in the picture. Appended after
        // the originals so every existing case index stays what it was.
        TextCase {
            name: "typo-list-markers",
            width: 244,
            height: 112,
            text: "First item\nSecond item that wraps to another line\nThird",
            options: typeset::line::Options {
                leading: Some(24.0),
                list: typeset::list::List {
                    marker: typeset::list::Marker::Decimal,
                    inside: false,
                },
                ..base
            },
            wrap: Some(220.0),
            at: [12.0, 8.0],
            box_size: [220.0, 96.0],
            align: typeset::line::Align::Left,
            valign: typeset::line::VAlign::Top,
            decorations: typeset::line::Decorations::default(),
            ink: 0x11181C,
        },
    ]
}
