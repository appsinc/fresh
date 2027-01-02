//! Every designed screen, rendered natively.
//!
//! One entry per artboard in `docs/specs/0013-v1-screens.md`. They take a
//! [`Palette`] and nothing else — these are **static renders**, not a working
//! editor. The layer tree and inspector values are fixtures, because
//! `crates/doc` and `crates/crdt` cannot supply real ones yet.
//!
//! The fixtures live in this module on purpose. A document model invented in
//! `crates/ui` to unblock a screen is how the real one ends up wrong, so they
//! stay in the shell and are deleted when `doc` lands.

use rune::El;
use ui::tokens::Palette;

pub(crate) mod auth;
pub(crate) mod code_panel;
pub(crate) mod collab;
pub(crate) mod colour_panel;
pub(crate) mod commands;
pub(crate) mod comments;
pub(crate) mod component_preview;
pub(crate) mod dashboard;
pub(crate) mod dashboard_more;
pub(crate) mod editor;
pub(crate) mod editor_depth;
pub(crate) mod effects_panel;
pub(crate) mod export_dialog;
pub(crate) mod foundations;
pub(crate) mod image_panel;
pub(crate) mod import_dialog;
pub(crate) mod insert;
pub(crate) mod inspector_grid;
pub(crate) mod inspector_layout;
pub(crate) mod inspector_panel;
pub(crate) mod inspector_position;
pub(crate) mod instance_panel;
pub(crate) mod jsx_panel;
pub(crate) mod layout_grid_panel;
pub(crate) mod mode_bar;
pub(crate) mod motion_panel;
pub(crate) mod motion_timeline;
pub(crate) mod paint_panel;
pub(crate) mod palette;
pub(crate) mod photo_panel;
pub(crate) mod proto_panel;
pub(crate) mod public;
pub(crate) mod rail;
pub(crate) mod search_panel;
pub(crate) mod settings_screens;
pub(crate) mod shader_panel;
pub(crate) mod share_modal;
pub(crate) mod shell;
pub(crate) mod stroke_panel;
pub(crate) mod theme_panel;
pub(crate) mod toasts;
pub(crate) mod typography_panel;
pub(crate) mod vector_panel;

/// One designed screen: its scene key, its caption, and how to draw it.
///
/// The scene key is what `--snap --scene <key>-<theme>` takes; the caption is
/// the strip at the top of the gallery, which is what makes a screenshot
/// self-describing in a pull request.
pub(crate) type Screen = (&'static str, &'static str, fn(Palette) -> El);

/// Every screen in `docs/specs/0013-v1-screens.md`, in design-file order.
pub(crate) const SCREENS: &[Screen] = &[
    ("d01", "D-01  Login", auth::login),
    ("d02", "D-02  Create account", auth::create_account),
    ("d03", "D-03  First-run welcome", auth::welcome),
    ("d04", "D-04  Connect your agent", auth::connect_agent),
    ("d04b", "D-04b Agent connected", auth::agent_connected),
    ("d05", "D-05  Connect a repo", auth::connect_repo),
    ("d06", "D-06  Dashboard · recents grid", dashboard::recents),
    ("d07", "D-07  Recents · list view", dashboard::list_view),
    (
        "d08",
        "D-08  All files & folders",
        dashboard_more::files_and_folders,
    ),
    (
        "d09",
        "D-09  Inside a folder",
        dashboard_more::inside_folder,
    ),
    (
        "d10",
        "D-10  Search results",
        dashboard_more::search_results,
    ),
    (
        "d11",
        "D-11  Shared with me",
        dashboard_more::shared_with_me,
    ),
    ("d12", "D-12  Archive", dashboard_more::archive),
    ("d13", "D-13  Dashboard empty state", dashboard::empty),
    ("d14", "D-14  Invite members", dashboard_more::invite),
    (
        "d15",
        "D-15  Editor · nothing selected",
        editor::nothing_selected,
    ),
    ("d16", "D-16  Editor · node selected", editor::node_selected),
    ("d16f", "D-16F Editor · focus mode", editor::focus_mode),
    ("d17", "D-17  Multi-select", editor_depth::multi_select),
    (
        "d18",
        "D-18  Text editing in place",
        editor_depth::text_editing,
    ),
    (
        "d19",
        "D-19  Component instance",
        editor_depth::component_instance,
    ),
    (
        "d20",
        "D-20  Frame tool, drawing",
        editor_depth::frame_drawing,
    ),
    (
        "d21",
        "D-21  Canvas · empty, new file",
        editor_depth::empty_canvas,
    ),
    ("d22", "D-22  Canvas · file loading", editor_depth::loading),
    ("d23", "D-23  Canvas · zoomed out", editor_depth::zoomed_out),
    (
        "d24",
        "D-24  Layers panel · expanded",
        editor_depth::layers_expanded,
    ),
    ("d25", "D-25  Pages · manage", editor_depth::pages),
    (
        "d26",
        "D-26  Components library",
        editor_depth::components_library,
    ),
    (
        "d27",
        "D-27  Theme / tokens panel",
        editor_depth::tokens_panel,
    ),
    ("d28", "D-28  Search in file", editor_depth::search_in_file),
    (
        "d29",
        "D-29  Inspector · layout",
        editor_depth::inspector_layout,
    ),
    (
        "d30",
        "D-30  Inspector · typography",
        editor_depth::inspector_type,
    ),
    (
        "d31",
        "D-31  Inspector · fill, stroke, effects",
        editor_depth::inspector_paint,
    ),
    (
        "d32",
        "D-32  Inspector · selection colours",
        editor_depth::selection_colours,
    ),
    (
        "d33",
        "D-33  Inspector · component properties",
        editor_depth::component_properties,
    ),
    (
        "d34",
        "D-34  Inspector · export settings",
        editor_depth::export_settings,
    ),
    ("d35", "D-35  Breakpoint bar", editor_depth::breakpoint_bar),
    (
        "d36",
        "D-36  Canvas · state switcher",
        editor_depth::state_switcher,
    ),
    ("d37", "D-37  JSX code panel", editor_depth::jsx_panel),
    (
        "d47",
        "D-47  Multiplayer · live cursors",
        collab::live_cursors,
    ),
    ("d48", "D-48  Follow mode", collab::follow_mode),
    ("d49", "D-49  Comment thread pinned", collab::comment_thread),
    ("d50", "D-50  Comments sidebar", collab::comments_sidebar),
    ("d51", "D-51  Share modal", collab::share_modal),
    ("d52", "D-52  Public link settings", collab::public_link),
    ("d53", "D-53  Sync & offline status", collab::sync_states),
    ("d54", "D-54  Command palette", commands::command_palette),
    ("d55", "D-55  Quick insert", commands::quick_insert),
    ("d56", "D-56  Export dialog", commands::export_dialog),
    (
        "d57",
        "D-57  Context menu · canvas",
        commands::context_canvas,
    ),
    ("d58", "D-58  Context menu · layer", commands::context_layer),
    ("d59", "D-59  Toasts & notifications", commands::toasts),
    ("d60", "D-60  Keyboard shortcuts", commands::shortcuts),
    (
        "d61",
        "D-61  Settings · account",
        settings_screens::settings_account,
    ),
    (
        "d62",
        "D-62  Settings · agent & MCP",
        settings_screens::settings_agent,
    ),
    (
        "d63",
        "D-63  Settings · appearance",
        settings_screens::settings_appearance,
    ),
    ("d64", "D-64  Public view · desktop", public::public_desktop),
    ("d65", "D-65  Public view · mobile", public::public_mobile),
    (
        "d66",
        "D-66  Public link · password gate",
        public::password_gate,
    ),
    ("f1", "F-1   Colour tokens", foundations::f1_colours),
    ("f2", "F-2   Type scale", foundations::f2_type),
    ("f3", "F-3   Icons", foundations::f3_icons),
    ("f4", "F-4   Base components", foundations::f4_components),
    ("f5", "F-5   Panel chrome", foundations::f5_panels),
];

#[must_use]
pub(crate) fn nth(i: usize, p: Palette) -> El {
    (SCREENS[i.min(SCREENS.len() - 1)].2)(p)
}

#[cfg(test)]
mod tests {
    use super::SCREENS;

    /// Every designed artboard has a screen. If this count drops, a screen was
    /// removed without the design file agreeing.
    #[test]
    fn every_designed_screen_is_registered() {
        assert_eq!(SCREENS.len(), 64, "the design file has 64 screens");
    }

    /// Scene keys become `--scene <key>-<theme>`, so a duplicate silently
    /// shadows a screen and its screenshot is never taken.
    #[test]
    fn scene_keys_are_unique() {
        let mut keys: Vec<&str> = SCREENS.iter().map(|s| s.0).collect();
        let before = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), before, "two screens share a scene key");
    }
}
