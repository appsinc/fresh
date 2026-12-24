//! Every designed screen, rendered natively.
//!
//! One function per artboard in `docs/specs/0013-v1-screens.md`. They take a
//! [`Palette`] and nothing else — these are **static renders**, not a working
//! editor. The layer tree and inspector values are fixtures, because
//! `crates/doc` and `crates/crdt` cannot supply real ones yet.
//!
//! The fixtures live here on purpose. A document model invented in `crates/ui`
//! to unblock a screen is how the real one ends up wrong, so they stay in the
//! shell and are deleted when `doc` lands.

use rune::El;
use ui::tokens::Palette;

mod auth;
mod dashboard;
mod editor;

/// Every screen the gallery can show, in the order the design file lists them.
pub(crate) const SCREENS: &[(&str, fn(Palette) -> El)] = &[
    ("D-16  Editor · node selected", editor::node_selected),
    ("D-15  Editor · nothing selected", editor::nothing_selected),
    ("D-16F Editor · focus mode", editor::focus_mode),
    ("D-06  Dashboard · recents", dashboard::recents),
    ("D-07  Dashboard · list view", dashboard::list_view),
    ("D-13  Dashboard · empty", dashboard::empty),
    ("D-01  Login", auth::login),
    ("D-04  Connect your agent", auth::connect_agent),
];

/// Look a screen up by its index, clamped.
#[must_use]
pub(crate) fn nth(i: usize, p: Palette) -> El {
    let idx = i.min(SCREENS.len() - 1);
    (SCREENS[idx].1)(p)
}

#[must_use]
pub(crate) fn title(i: usize) -> &'static str {
    SCREENS[i.min(SCREENS.len() - 1)].0
}
