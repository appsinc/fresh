//! A component's thumbnail, for D-26's library cards.
//!
//! # Why this is not the canvas
//!
//! Canvas content is a custom GPU draw in one Rune element (D-005), and the
//! rail is ordinary Rune chrome. A thumbnail inside the rail cannot come from
//! the compositor, so it is built from the component's own tree as Rune
//! elements and scaled down to fit the card's plate.
//!
//! **That is a second way to draw a document, and it is deliberately a small
//! one.** It reads the same classes the canvas reads, through the same
//! `doc::layout` and `client::paint`, and it draws boxes and nothing else: no
//! text, no images, no variants. A thumbnail that tried to be exact would be
//! the second render path `0005-canvas-renderer.md` forbids; one that is
//! visibly a diagram is chrome, like the layer rail's glyphs.

use std::collections::BTreeMap;

use doc::layout::{Axis, Layout, Sizing};
use doc::theme::Theme;
use rune::{El, col, el, row};
use ui::c;
use ui::tokens::Palette;

/// The plate a thumbnail sits in: the artboard's numbers.
const PLATE_H: f32 = 44.0;
const PLATE_W: f32 = 94.0;

/// How deep a thumbnail draws. Four levels is more than any card shows at
/// this size, and it is what stops a pathological document from building a
/// thousand elements for a 44-point box.
const DEPTH: u8 = 4;

/// An empty variant selection: the table's own defaults.
fn alloc_map() -> BTreeMap<String, String> {
    BTreeMap::new()
}

/// The card's preview plate, with the component drawn in it.
#[must_use]
pub(super) fn plate(tree: &doc::jsx::Tree, theme: &Theme, p: Palette) -> El {
    // **The root's classes usually come from a `cva()` table, not from a
    // `class` attribute.** A component declares `className={button({variant,
    // size})}`, so reading the attribute alone found nothing and every
    // thumbnail came out empty. The table resolved at its own defaults is
    // what an instance of it would draw with nothing overridden.
    let base = client::component::table(tree)
        .map(|cva| cva.resolve(&cva.effective(&alloc_map())))
        .unwrap_or_default();
    let (w, h) = natural(&tree.root, &base, theme);
    // Fit, never magnify: a 40-point chip blown up to fill the plate would
    // say the component is bigger than it is.
    let scale = (PLATE_W / w).min(PLATE_H / h).min(1.0);
    row()
        .key("cmp-plate")
        .w_full()
        .h(PLATE_H)
        .center()
        .radius(4.0)
        .fill(c(p.canvas))
        // The clip goes on the *unscaled* parent: a scaled subtree's own clip
        // scales with it, so clipping the thumbnail itself would do nothing.
        .clip_rounded(4.0)
        .child(
            node(&tree.root, &base, theme, p, 0).scale(if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            }),
        )
}

/// One node of the component, as an element.
fn node(source: &doc::jsx::Node, base: &str, theme: &Theme, p: Palette, depth: u8) -> El {
    // **Text is a bar**, which is what the artboard's own previews draw. A
    // thumbnail that set type at this size would be illegible and would need
    // the atlas, which belongs to the canvas; a bar says "words go here",
    // which is all a 44-point plate can say.
    if source
        .props()
        .any(|(key, value)| key == "tag" && value == doc::jsx::TEXT_TAG)
    {
        let glyphs = source
            .props()
            .find(|(key, _)| *key == "text")
            .map_or(0, |(_, value)| value.chars().count());
        let width = (glyphs as f32 * 2.5).clamp(8.0, PLATE_W);
        return el()
            .key("t")
            .w(width)
            .h(3.0)
            .radius(2.0)
            .fill(c(p.line_strong));
    }
    let own = source
        .props()
        .find(|(key, _)| *key == "class")
        .map_or("", |(_, value)| value);
    let class = if own.is_empty() {
        base.to_owned()
    } else {
        format!("{base} {own}")
    };
    let (classes, _) = doc::class::parse(&class, theme);
    let layout = Layout::read(&classes, Axis::Row, theme);

    let mut out = if layout.axis.is_horizontal() {
        row()
    } else {
        col()
    };
    out = out
        .key("n")
        .gap(layout.gap.0)
        .px(layout.padding[3])
        .py(layout.padding[0]);
    match layout.width {
        Sizing::Fixed(w) => out = out.w(w),
        // Fill means "as wide as the parent", and in a thumbnail the parent
        // is the plate. Without this a filling frame collapses to its content
        // and the preview comes out empty.
        Sizing::Fill => out = out.w(PLATE_W),
        Sizing::Hug => {}
    }
    match layout.height {
        Sizing::Fixed(h) => out = out.h(h),
        Sizing::Fill => out = out.h(PLATE_H),
        Sizing::Hug => {}
    }
    let fill = client::paint::from_classes(&classes, theme);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    out = out.fill(rune::Color::srgba_u8(
        byte(fill[0]),
        byte(fill[1]),
        byte(fill[2]),
        byte(fill[3]),
    ));
    if depth < DEPTH {
        for child in source.children() {
            // Only the root takes the table: a child has classes of its own.
            out = out.child(node(child, "", theme, p, depth + 1));
        }
    }
    out
}

/// What size the component wants to be drawn at.
///
/// Its declared size when it has one, which is the common case: a component
/// made from a frame a designer drew carries `w-[Npx] h-[Npx]`. Otherwise the
/// plate's own size, so the scale comes out at one and the thumbnail is drawn
/// at whatever size its content gives it.
fn natural(source: &doc::jsx::Node, base: &str, theme: &Theme) -> (f32, f32) {
    let own = source
        .props()
        .find(|(key, _)| *key == "class")
        .map_or("", |(_, value)| value);
    let class = if own.is_empty() {
        base.to_owned()
    } else {
        format!("{base} {own}")
    };
    let (classes, _) = doc::class::parse(&class, theme);
    let layout = Layout::read(&classes, Axis::Row, theme);
    (
        match layout.width {
            Sizing::Fixed(w) if w > 0.0 => w,
            _ => PLATE_W,
        },
        match layout.height {
            Sizing::Fixed(h) if h > 0.0 => h,
            _ => PLATE_H,
        },
    )
}

/// An empty plate, for a component whose source will not parse.
#[must_use]
pub(super) fn blank(p: Palette) -> El {
    row()
        .key("cmp-plate")
        .w_full()
        .h(PLATE_H)
        .center()
        .radius(4.0)
        .fill(c(p.canvas))
        .child(el().key("b").size(24.0, 10.0).radius(2.0).fill(c(p.well)))
}
