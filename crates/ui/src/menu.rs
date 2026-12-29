//! Popovers and context menus: the surface, the rows, the separator.
//!
//! Like everything in this crate these **draw and do not decide**. Where a menu
//! is anchored, what each row does and whether it is open at all are the
//! caller's — `El::anchored` and `El::anchored_rect` do the positioning, and
//! `apps/desktop` hangs the handlers.
//!
//! # Why a row carries its shortcut
//!
//! A menu is the only place a person finds out that `F2` renames. Figma and
//! Paper both put the key on the right of the item that runs it, and somebody
//! coming from either expects to learn the keyboard by opening a menu once. A
//! row therefore takes an optional shortcut and reserves no lane when it has
//! none, so a menu of plain items does not look like a table with an empty
//! column.
//!
//! # The lane rule
//!
//! Every row reserves a fixed 16pt icon lane whether or not it draws an icon,
//! for the reason `apps/desktop/src/rail.rs` reserves one: labels that shift
//! when a neighbour has no icon are visible immediately, and a menu is mostly
//! neighbours.

use crate::control::{c, clear, label_style, ui_style};
use crate::tokens::{Palette, radius, space};
use rune::{El, col, el, row, text};

/// The width every menu in the product uses.
///
/// One number rather than a per-menu choice: menus that differ by a few points
/// read as a mistake when two of them open in the same session, and nothing in
/// the product needs a wider one.
pub const WIDTH: f32 = 260.0;

/// The floating surface: fill, hairline, radius, and the shadow that separates
/// it from whatever it covers.
///
/// Takes its children already built. It does **not** position itself — the
/// caller adds `.anchored(..)` or `.anchored_rect(..)`, because only the caller
/// knows whether this menu belongs to a trigger or to a cursor.
#[must_use]
pub fn surface(key: &str, p: Palette, items: Vec<El>) -> El {
    let mut menu = col()
        .key(key)
        .w(WIDTH)
        .radius(radius::CARD)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        // Without this the rows' square corners show through the surface's
        // rounded ones — the seam `AGENTS.md` records under the Rune traps.
        .clip_rounded(radius::CARD)
        .shadow(12.0, 32.0, c(p.shadow));
    for item in items {
        menu = menu.child(item);
    }
    menu
}

/// One row: an optional icon, a label, and an optional shortcut.
///
/// `on` fills the row the way an open destination is filled elsewhere in the
/// rail, so "where I am" reads the same in a menu as it does outside one.
#[must_use]
pub fn item(key: &str, label: &str, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .h(30.0)
        .center_y()
        .gap(space::S4)
        .px(space::S4)
        .mx(space::S2)
        .radius(radius::CONTROL)
        .child(
            text(label.to_owned())
                .font(ui_style())
                .color(c(p.text))
                .grow(1.0),
        )
}

/// [`item`], with the key that runs it on the right.
#[must_use]
pub fn item_keyed(key: &str, label: &str, shortcut: &str, p: Palette) -> El {
    item(key, label, p).child(
        text(shortcut.to_owned())
            .font(label_style())
            .color(c(p.text_faint)),
    )
}

/// [`item`], with a 16pt icon in the lane every row reserves.
#[must_use]
pub fn item_icon(key: &str, label: &str, icon: &'static rune::Icon, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .h(30.0)
        .center_y()
        .gap(space::S4)
        .px(space::S4)
        .mx(space::S2)
        .radius(radius::CONTROL)
        .child(
            row()
                .key("ic")
                .center()
                .size(16.0, 16.0)
                .child(rune::icon(icon, 16.0).color(c(p.text_dim))),
        )
        .child(
            text(label.to_owned())
                .font(ui_style())
                .color(c(p.text))
                .grow(1.0),
        )
}

/// The hairline between two groups of items.
#[must_use]
pub fn rule(key: &str, p: Palette) -> El {
    el().key(key).w_full().h(1.0).my(space::S2).fill(c(p.line))
}

/// Vertical breathing room at the top and bottom of a surface.
///
/// A separate element rather than padding on the surface, because the search
/// field and the identity header in the two rail popovers run edge to edge and
/// padding would inset them too.
#[must_use]
pub fn pad(key: &str) -> El {
    el().key(key).w_full().h(space::S2)
}

/// A row that is the current one, marked the way the workspace switcher marks
/// the workspace you are in.
#[must_use]
pub fn item_checked(key: &str, label: &str, trailing: &str, on: bool, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .h(30.0)
        .center_y()
        .gap(space::S4)
        .px(space::S4)
        .mx(space::S2)
        .radius(radius::CONTROL)
        .fill(clear())
        .child(
            text(label.to_owned())
                .font(ui_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(
            text(trailing.to_owned())
                .font(label_style())
                .color(c(p.text_faint)),
        )
        // A fixed lane whether or not the tick is drawn, so the names line up
        // — the one thing a switcher must get right.
        .child(row().key("tick").center().size(14.0, 14.0).child(if on {
            rune::icon(&crate::icon::CONFIRM, 14.0).color(c(p.text))
        } else {
            el().key("gap").size(14.0, 14.0)
        }))
}
