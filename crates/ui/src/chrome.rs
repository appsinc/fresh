//! The editor shell: tab bar, rail, canvas, inspector, toolbar dock.
//!
//! Every editor screen in `docs/specs/0013-v1-screens.md` is this shell plus one
//! difference, so the shell is built once and the screens configure it. Widths
//! come from the `container` tokens, not from numbers typed here.
//!
//! Like everything in this crate these **draw and do not decide** — what is
//! selected, which panel is open and what the canvas holds are all the caller's.

use rune::{El, col, el, row, text};

// Artwork chrome lives in its own file at the 800-line cap; re-exported here
// so every caller keeps one import for "the panel furniture".
pub use crate::artwork::{artwork_frame, artwork_ink, artwork_plate};

use crate::control::{body_style, status_style, ui_style};
use crate::tokens::{Palette, container, radius, space};
use crate::{c, clear};

/// The macOS traffic lights. Decorative here: the real ones are the window's.
#[must_use]
pub fn traffic_lights() -> El {
    let dot = |k: &str, rgb: (u8, u8, u8)| {
        el().key(k)
            .size(12.0, 12.0)
            .radius(6.0)
            .fill(rune::Color::srgba_u8(rgb.0, rgb.1, rgb.2, 255))
    };
    row()
        .key("traffic")
        .gap(space::S4)
        .center_y()
        .child(dot("close", (255, 95, 87)))
        .child(dot("min", (255, 189, 46)))
        .child(dot("max", (40, 200, 64)))
}

/// Which document a tab stands for, which is what picks its glyph.
///
/// The dashboard is not a file and does not close, so it carries neither the
/// frame icon nor the close control. Encoding that as a kind rather than as
/// two call sites is what stops a file tab from losing its close control the
/// next time somebody adds a third tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKind {
    /// The workspace itself. Always open, never closes.
    Dashboard,
    /// An open file.
    File,
}

/// A document tab, from D-16's tab bar.
///
/// **The asymmetric padding is the artboard's, not a slip.** An active file
/// tab carries a close control, so its right padding is 6 against the left's
/// 10: the control's own box supplies the rest. A symmetric 10 puts the glyph
/// visibly too far from the edge, which is the kind of difference that reads
/// as "slightly off" without anyone being able to name it.
#[must_use]
pub fn tab(key: &str, label: &str, kind: TabKind, active: bool, p: Palette) -> El {
    tab_with(key, label, kind, active, None, p)
}

/// A tab, with the close control as its own element so it can carry a handler
/// of its own.
///
/// **Separate, because closing is not opening.** Drawn inside the tab's own
/// press area, a click on the cross selected the tab instead of closing it,
/// which is why the control did nothing for as long as it existed.
#[must_use]
pub fn tab_with(
    key: &str,
    label: &str,
    kind: TabKind,
    active: bool,
    close: Option<El>,
    p: Palette,
) -> El {
    let t = tab_body(key, label, kind, active, close.is_some(), p);
    match close {
        Some(close) => t.child(close),
        None => t,
    }
}

fn tab_body(key: &str, label: &str, kind: TabKind, active: bool, closes: bool, p: Palette) -> El {
    let fg = if active { p.text } else { p.text_faint };
    let glyph = match kind {
        TabKind::Dashboard => &crate::icon::DASHBOARD,
        TabKind::File => &crate::icon::FRAME,
    };
    row()
        .key(key)
        .center_y()
        .gap(space::S3)
        .h(28.0)
        .pl(TAB_PAD)
        .pr(if closes { space::S3 } else { TAB_PAD })
        .radius(radius::CONTROL)
        .fill(if active { c(p.panel) } else { clear() })
        .child(rune::icon(glyph, 14.0).color(c(fg)))
        .child(text(label).font(body_style()).color(c(fg)))
}

/// A layer row's disclosure triangle, as a pressable box.
///
/// **It takes `open`, because the glyph is the state.** Handed a fixed
/// chevron, a folded row still pointed down: the control said the subtree was
/// open while its children were plainly gone.
#[must_use]
pub fn fold_control(open: bool, p: Palette) -> El {
    row().key("fold").center().size(15.0, 15.0).child(
        rune::icon(
            if open {
                &crate::icon::CHEVRON
            } else {
                &crate::icon::CHEVRON_RIGHT
            },
            9.0,
        )
        .color(c(p.text_faint)),
    )
}

/// The cross on an open file's tab.
#[must_use]
pub fn tab_close(key: &str, p: Palette) -> El {
    row()
        .key(key)
        .center()
        .size(18.0, 18.0)
        .radius(radius::CONTROL)
        .child(rune::icon(&crate::icon::CLOSE, 12.0).color(c(p.text_faint)))
}

/// The control that opens another file, at the end of the tab bar.
///
/// Separate from [`tab_bar`] so the handler lives at the call site, which is
/// where the state it needs is. The bar itself knows nothing about files.
#[must_use]
pub fn tab_add(key: &str, p: Palette) -> El {
    row()
        .key(key)
        .center()
        .size(24.0, 24.0)
        .radius(radius::CONTROL)
        .child(rune::icon(&crate::icon::ADD, 16.0).color(c(p.text_faint)))
}

/// The window's top strip: traffic lights, then open documents.
#[must_use]
pub fn tab_bar(p: Palette, tabs: Vec<El>) -> El {
    bar(p, tabs, true)
}

/// The same bar for a **real window**, which already has real buttons.
///
/// The artboards draw traffic lights inside the tab bar because an artboard
/// depicts a whole window — it has no title bar of its own to borrow. A live
/// screen does: macOS draws the real three at (7, 6), and drawing ours as well
/// put **two sets on screen**, one under the other. The gallery keeps the
/// drawn ones so it still matches what was designed; the app does not.
#[must_use]
pub fn window_tab_bar(p: Palette, tabs: Vec<El>) -> El {
    bar(p, tabs, false)
}

/// The tab bar's own height, and the inline padding either side of it.
///
/// Both are the artboard's literals rather than scale steps, because the bar
/// predates the scale and matching it is the point. `14` sits between `S5`
/// (12) and `S6` (16); rounding it to either moves every tab.
const TAB_BAR_H: f32 = 36.0;
const TAB_BAR_PAD: f32 = 14.0;
const TAB_PAD: f32 = 10.0;

fn bar(p: Palette, tabs: Vec<El>, lights: bool) -> El {
    let mut b = row()
        .key("tab-bar")
        .w_full()
        .h(TAB_BAR_H)
        .center_y()
        .gap(space::S4)
        .px(TAB_BAR_PAD)
        .fill(c(p.bg));
    if lights {
        b = b.child(traffic_lights());
    } else {
        // The real buttons sit over this space, so it is reserved rather than
        // reclaimed — without it the first tab slides under them.
        b = b.child(el().key("tl-inset").size(60.0, 12.0));
    }
    // **The rule is an element, not a border.** `El::border` draws all four
    // sides, and a box with a line down its left edge where the artboard has
    // none is a defect you only see against the artboard.
    col()
        .key("tab-bar-wrap")
        .w_full()
        .child(b.children(tabs))
        .child(el().key("tab-rule").w_full().h(1.0).fill(c(p.line)))
}

/// What the status bar is reporting, from D-16's bottom strip.
///
/// A struct rather than six positional arguments because five of them are
/// strings: a call site that transposed `saved` and `size` would compile, and
/// the capture would look plausible enough to pass a glance.
#[derive(Debug)]
pub struct Status<'a> {
    /// The sync dot's colour. Green when synced, amber while syncing, red off.
    pub tone: crate::tokens::Color,
    /// What the dot means, spelled out: "Synced", "Offline", "Syncing".
    pub sync: &'a str,
    /// When the file last committed: "Saved 3 min ago".
    pub saved: &'a str,
    /// Which breakpoint chip is lit, as an index into `sm`, `md`, `lg`.
    pub breakpoint: usize,
    /// The selected frame's size: "1440 × 900".
    pub size: &'a str,
    /// Whether an agent is attached over MCP.
    pub agent: bool,
}

/// One breakpoint chip. Public so the live editor can bind a press to it;
/// the static screens compose the same chip into a dimmed readout.
#[must_use]
pub fn breakpoint_chip(label: &'static str, on: bool, p: Palette) -> El {
    row()
        .key(label)
        .center()
        .h(18.0)
        .px(space::S4)
        .radius(radius::CONTROL)
        .fill(if on { c(p.accent) } else { clear() })
        .child(
            text(label)
                .font(crate::control::chip_style())
                .color(c(if on { p.on_accent } else { p.text_faint })),
        )
}

/// The pill the chips sit in.
#[must_use]
pub fn breakpoint_pill(chips: Vec<El>, p: Palette) -> El {
    row()
        .key("bp")
        .center_y()
        .gap(space::S1)
        .px(space::S1)
        .py(space::S1)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .children(chips)
}

/// The three breakpoint chips, as one pill.
fn breakpoints(p: Palette, active: usize) -> El {
    breakpoint_pill(
        ["sm", "md", "lg"]
            .into_iter()
            .enumerate()
            .map(|(i, label)| breakpoint_chip(label, i == active, p))
            .collect(),
        p,
    )
}

/// D-16's bottom strip: what is saved, where, how wide, and who is attached.
///
/// **It replaced a debug caption**, which is why it carries the sync state in
/// words as well as in a dot. A coloured dot alone is not a status: it tells
/// somebody who already knows the convention what they already knew, and tells
/// everybody else that something is green.
#[must_use]
pub fn status_bar(p: Palette, st: &Status<'_>) -> El {
    // **A readout, and dimmed to say so**, for the static screens: their
    // chips report a drawn state and a chip that took a click and changed
    // nothing would be worse than one that plainly cannot.
    status_bar_with(p, st, unbuilt(breakpoints(p, st.breakpoint)))
}

/// [`status_bar`] with the breakpoint chips supplied by the caller — the live
/// editor binds a press to each one (D-35), which this crate cannot do for it
/// because the handlers close over the app's own state.
#[must_use]
pub fn status_bar_with(p: Palette, st: &Status<'_>, chips: El) -> El {
    let rule = |k: &str| el().key(k).size(1.0, 12.0).fill(c(p.line));
    let mut bar = row()
        .key("status")
        .w_full()
        .h(28.0)
        .center_y()
        .gap(STATUS_GAP)
        .px(space::S5)
        .fill(c(p.panel))
        .child(
            row()
                .key("sync")
                .center_y()
                .gap(space::S3)
                .child(el().key("dot").size(6.0, 6.0).radius(3.0).fill(c(st.tone)))
                .child(text(st.sync).font(status_style()).color(c(p.text_dim))),
        )
        .child(rule("r1"))
        .child(text(st.saved).font(status_style()).color(c(p.text_faint)))
        // Two growing spacers, which is what centres the chips in the bar
        // rather than between its neighbours.
        .child(row().key("sp1").grow(1.0))
        .child(chips)
        .child(row().key("sp2").grow(1.0))
        .child(
            text(st.size)
                .font(crate::control::mono_label_style())
                .color(c(p.text_faint)),
        )
        .child(rule("r2"));
    if st.agent {
        bar = bar.child(
            row()
                .key("agent")
                .center_y()
                .h(18.0)
                .gap(5.0)
                .pl(space::S3)
                .pr(7.0)
                .radius(radius::CONTROL)
                .child(rune::icon(&crate::icon::AGENT, 12.0).color(c(p.agent)))
                .child(text("MCP connected").font(status_style()).color(c(p.agent))),
        );
    } else {
        bar = bar.child(text("No agent").font(status_style()).color(c(p.text_faint)));
    }
    // The strip's own top rule, for the reason `bar` states above.
    col()
        .key("status-wrap")
        .w_full()
        .child(el().key("status-rule").w_full().h(1.0).fill(c(p.line)))
        .child(bar)
}

/// The gap between the status bar's groups, from the artboard.
const STATUS_GAP: f32 = 10.0;

/// The left rail: pages, then layers. 240pt, from `container::RAIL`.
#[must_use]
pub fn rail(p: Palette, sections: Vec<El>) -> El {
    // Ported from the artboard, which gives the rail a right edge, its own
    // padding and a 2px rhythm between rows. Without them every row sat flush
    // against the window edge and the panel had no boundary at all.
    col()
        .key("rail")
        .w(container::RAIL)
        .h_full()
        .fill(c(p.panel))
        // The artboard's right edge is drawn by the caller as a 1px divider:
        // Rune has a uniform `border` and no per-side one, and a box border
        // would draw three edges nobody asked for.
        .pt(space::S4)
        .pb(10.0)
        .px(space::S4)
        .gap(space::S1)
        .children(sections)
}

/// The rail, with a foot that is pinned rather than laid out after the rest.
///
/// # Why this is not [`rail`] with a spacer in it
///
/// It was, and the foot fell off the bottom of the window. A spacer only
/// pushes the account block down while the column fits; the moment anything
/// makes the body taller than the viewport — a long file list beside it, a
/// short window, twenty projects — the column grows past the window edge and
/// takes signing out with it, silently, because an overflowing flex column
/// draws exactly as if nothing were wrong.
///
/// So the two regions are separated structurally. `body` is the only thing
/// that may shrink (`min_h(0.0)`) and the only thing that scrolls; `foot` is
/// laid out after it at its natural height and therefore always on screen.
/// `container::RAIL_DOCK` is what the foot needs, and the window's minimum
/// height is built from it so the body can never be squeezed to nothing.
#[must_use]
pub fn rail_docked(p: Palette, sections: Vec<El>, foot: Vec<El>) -> El {
    col()
        .key("rail")
        .w(container::RAIL)
        .h_full()
        .min_h(0.0)
        .fill(c(p.panel))
        .pt(space::S4)
        .pb(10.0)
        .px(space::S4)
        .child(
            col()
                .key("rail-body")
                .w_full()
                .grow(1.0)
                // Both are required. Without `min_h` the column is sized to
                // its content and `scroll` has nothing to clip against, which
                // is the bug this function exists to make unrepresentable.
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                // One child, not `children(sections)`: a Rune scroll
                // viewport is a box around a single content element, and a
                // viewport with four siblings in it took the gesture and
                // moved nothing.
                .child(
                    col()
                        .key("rail-stack")
                        .w_full()
                        .gap(space::S1)
                        .children(sections),
                ),
        )
        .child(
            col()
                .key("rail-foot")
                .w_full()
                .gap(space::S1)
                .children(foot),
        )
}

/// The right inspector. 264pt, from `container::INSPECTOR`.
#[must_use]
pub fn inspector(p: Palette, sections: Vec<El>) -> El {
    row()
        .key("inspector")
        .w(container::INSPECTOR)
        .h_full()
        // The edge is a sibling element, not a border: `El::border` draws all
        // four sides, and the panel's right edge is the window's.
        .child(el().key("ins-edge").w(1.0).h_full().fill(c(p.line)))
        .child(
            col()
                .key("ins-body")
                .grow(1.0)
                .h_full()
                .fill(c(p.panel))
                // Scrolls, since D-37 put the selection's source at the
                // bottom: a copy button below the fold with no way down to
                // it is a dead control. Same recipe as the rail: `min_h(0)`
                // so the viewport has something to clip against, one child
                // so the gesture has one content element to move.
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .child(col().key("ins-stack").w_full().children(sections)),
        )
}

/// A property group's heading, from D-16's inspector.
///
/// **Not [`section_header`].** The rail's headings are 9px uppercase and
/// tracked; these are 10px title case at full brightness, 26 high rather than
/// 28. They look like the same component and are not, and drawing one with the
/// other is the kind of difference that reads as "the panel feels off" without
/// anyone being able to point at it.
#[must_use]
pub fn prop_header(key: &str, title: &str, end: Option<El>, p: Palette) -> El {
    let r = row()
        .key(key)
        .w_full()
        .h(26.0)
        .center_y()
        .pl(SECTION_PAD)
        .pr(space::S3)
        .child(
            text(title.to_owned())
                .font(crate::control::tab_label_style())
                .color(c(p.text))
                .grow(1.0),
        );
    match end {
        Some(end) => r.child(end),
        None => r,
    }
}

/// The column a property group's fields sit in: 10 either side, 10 under, 6
/// between.
#[must_use]
pub fn prop_group(key: &str, rows: Vec<El>) -> El {
    col()
        .key(key)
        .w_full()
        .px(SECTION_PAD)
        .pb(SECTION_PAD)
        .gap(space::S3)
        .children(rows)
}

/// A collapsible heading inside a panel. Uppercase, tracked, faint — the
/// vocabulary F-5 sets for panel chrome.
#[must_use]
pub fn section_header(key: &str, title: &str, p: Palette) -> El {
    section_row(key, title, None, None, None, p)
}

/// A section header with everything D-16 gives one: a disclosure chevron, a
/// glyph that names the section, and a control at the end.
///
/// `open` of `None` draws no chevron, which is how the dashboard's headers are
/// drawn; `Some` draws one pointing down or right. The `end` slot is where the
/// add control goes, and it is a whole element rather than a flag so the
/// handler for it lives at the call site with the state it needs.
#[must_use]
pub fn section_row(
    key: &str,
    title: &str,
    icon: Option<&'static rune::Icon>,
    open: Option<bool>,
    end: Option<El>,
    p: Palette,
) -> El {
    let mut r = row().key(key).w_full().h(28.0).center_y().gap(space::S3);
    // No chevron means no 10px box either: the dashboard's headers start at
    // the panel's own padding, and reserving space for a control that is never
    // drawn would indent them against their own artboard.
    r = match open {
        Some(true) => r
            .pl(SECTION_PAD)
            .child(rune::icon(&crate::icon::CHEVRON, 10.0).color(c(p.text_faint))),
        Some(false) => r
            .pl(SECTION_PAD)
            .child(rune::icon(&crate::icon::CHEVRON_RIGHT, 10.0).color(c(p.text_faint))),
        None => r.pl(space::S5),
    };
    if let Some(icon) = icon {
        r = r.child(rune::icon(icon, 14.0).color(c(p.text_faint)));
    }
    r = r.pr(space::S3).child(
        text(title.to_uppercase())
            .font(crate::control::caps_style())
            .color(c(p.text_dim))
            .grow(1.0),
    );
    match end {
        Some(end) => r.child(end),
        None => r,
    }
}

/// The section header's left padding when it carries a chevron.
const SECTION_PAD: f32 = 10.0;

/// The rail's file header: the file's name, and the control that hides the
/// rail.
#[must_use]
pub fn rail_header(key: &str, name: &str, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .h(32.0)
        .center_y()
        .gap(space::S4)
        .pl(space::S5)
        .pr(space::S4)
        .child(
            text(name.to_owned())
                .font(ui_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(
            row()
                .key("collapse")
                .center()
                .size(24.0, 24.0)
                .radius(radius::CONTROL)
                .child(rune::icon(&crate::icon::TOGGLE_ONE_PANEL, 15.0).color(c(p.text_faint))),
        )
}

/// A control that is drawn because the artboard draws it and does not work yet.
///
/// **Dimmed, at `--opacity-disabled`.** The alternative is a control that
/// takes a click and does nothing, which is indistinguishable from a broken
/// one; a person has no way to tell "not built" from "just failed". Wrapping
/// them is also a list: what is wrapped here is exactly what is left to wire.
#[must_use]
pub fn unbuilt(el: El) -> El {
    el.opacity(crate::tokens::opacity::DISABLED)
}

/// The rail's segmented control: Design, Components, Theme.
///
/// Takes the labels so the caller owns the order and the handlers, and because
/// a segmented control that hardcoded three strings would need rewriting the
/// first time a fourth tab appeared.
#[must_use]
pub fn rail_tabs(key: &str, tabs: &[(&str, bool)], p: Palette) -> El {
    rail_tab_strip(
        key,
        tabs.iter()
            .map(|(label, on)| rail_tab(label, *on, p))
            .collect(),
        p,
    )
}

/// The strip a set of [`rail_tab`] cells sits in.
///
/// **Split from [`rail_tabs`] so a caller can attach handlers.** `crates/ui`
/// cannot know what pressing a tab does, and the version that took labels
/// alone could only ever draw tabs that did nothing -- which is what the
/// Components and Theme tabs were.
#[must_use]
pub fn rail_tab_strip(key: &str, cells: Vec<El>, p: Palette) -> El {
    let mut strip = row()
        .key(key)
        .w_full()
        .center_y()
        .gap(space::S1)
        .px(space::S1)
        .py(space::S1)
        .mx(space::S3)
        .my(space::S3)
        .radius(radius::CONTROL)
        .fill(c(p.well));
    for cell in cells {
        strip = strip.child(cell);
    }
    strip
}

/// One tab of the rail's strip.
#[must_use]
pub fn rail_tab(label: &str, on: bool, p: Palette) -> El {
    row()
        .key(label)
        .center()
        .grow(1.0)
        .h(22.0)
        // 3px, not `radius::CONTROL`: the cell sits inside a 4px radius with
        // 2px of padding, and matching the parent's radius leaves a visible
        // sliver of well at each corner.
        .radius(3.0)
        .fill(if on { c(p.raised) } else { clear() })
        .child(
            text(label.to_owned())
                .font(crate::control::tab_label_style())
                .color(c(if on { p.text } else { p.text_faint })),
        )
}

/// One cell of the floating toolbar.
#[derive(Debug, Clone, Copy)]
pub struct ToolCell {
    pub icon: &'static rune::Icon,
    /// Draw a caret, for a tool that has more than one shape behind it.
    pub caret: bool,
    /// This is the tool in force.
    pub active: bool,
    /// The tool exists in the design and does not work yet.
    ///
    /// **Drawn at `--opacity-disabled` rather than omitted.** Leaving it out
    /// would make the toolbar disagree with the artboard; drawing it at full
    /// strength would make it a control that swallows a click and does
    /// nothing. The dimmed state is the third option, and it is the one the
    /// design system already has a token for.
    pub available: bool,
}

/// D-16's floating toolbar.
///
/// The dock's own shadow is drawn by Rune, and the two dividers are elements
/// rather than gaps because the artboard gives them a colour.
#[must_use]
pub fn tool_cell(key: &str, cell: &ToolCell, p: Palette) -> El {
    let caret = cell.caret.then(|| tool_caret(cell, p));
    tool_cell_impl(key, cell, caret, p)
}

/// The same cell with a pressable caret the app built and handled: the row's
/// own press arms the tool, the caret's press opens the shape menu behind it.
/// Two controls in one row, the shape the layer rows' fold triangle already
/// uses, so the caret carries its own handler rather than the row deciding
/// from where the press landed.
#[must_use]
pub fn tool_cell_with_caret(key: &str, cell: &ToolCell, caret: El, p: Palette) -> El {
    tool_cell_impl(key, cell, Some(caret), p)
}

/// The caret glyph in the cell's own ink, for the app to wrap and handle.
/// One builder, so a pressable caret and a drawn one cannot drift apart.
#[must_use]
pub fn tool_caret(cell: &ToolCell, p: Palette) -> El {
    rune::icon(&crate::icon::CHEVRON, 8.0).color(c(crate::control::fade(tool_ink(cell, p), 0.6)))
}

/// The icon ink for a cell in this state: on-accent when active, dim
/// otherwise, faded to the disabled token when the tool does not work yet.
fn tool_ink(cell: &ToolCell, p: Palette) -> crate::tokens::Color {
    let fg = if cell.active { p.on_accent } else { p.text_dim };
    if cell.available {
        fg
    } else {
        crate::control::fade(fg, crate::tokens::opacity::DISABLED)
    }
}

fn tool_cell_impl(key: &str, cell: &ToolCell, caret: Option<El>, p: Palette) -> El {
    let fg = tool_ink(cell, p);
    let mut t = row()
        .key(key)
        .center_y()
        .gap(1.0)
        .h(32.0)
        .pl(space::S4)
        .pr(if caret.is_some() {
            space::S2
        } else {
            space::S4
        })
        .radius(radius::CARD)
        .fill(if cell.active { c(p.accent) } else { clear() })
        .child(rune::icon(cell.icon, 18.0).color(c(fg)));
    if let Some(caret) = caret {
        t = t.child(caret);
    }
    t
}

/// A divider inside the dock. The artboard gives it a colour, so it is an
/// element rather than a gap.
#[must_use]
pub fn tool_divider(key: &str, p: Palette) -> El {
    el().key(key)
        .size(1.0, 20.0)
        .mx(space::S2)
        .fill(c(p.line_strong))
}

/// The dock the cells sit in, from D-16's `FloatingToolbar`.
///
/// Takes built cells so each one's handler lives at the call site, with the
/// state it needs -- the same shape as [`tab`] and [`tab_bar`].
#[must_use]
pub fn toolbar(p: Palette, cells: Vec<El>) -> El {
    row()
        .key("toolbar")
        .center_y()
        .gap(space::S1)
        .h(44.0)
        .px(space::S3)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        // `0 8px 24px` at 45% black, from the artboard. Without it the dock
        // sits flat on the canvas and stops reading as floating over it, which
        // is the one thing its whole shape is for.
        .shadow(8.0, 24.0, c(p.shadow))
        .children(cells)
}

/// The ink the user's artwork is drawn in.
///
/// Literal, not a token: artwork does not follow the app theme (D-022). What
/// One `Label  value` pair in the inspector. Figma's vocabulary, never
/// Tailwind's (D-022) — a designer reads `16`, not `p-4`.
#[must_use]
pub fn field_row(key: &str, label: &str, value: &str, p: Palette) -> El {
    focusable_row(key, label, value, false, p)
}

/// The same row, told whether the inspector's focus is on it.
///
/// Separate from [`field_row`] rather than a new parameter because 63 designed
/// screens call that one and none of them have a focus to pass. The focused
/// state is an accent ring on the value well — the control is still the same
/// control, which is the point.
#[must_use]
pub fn focusable_row(key: &str, label: &str, value: &str, focused: bool, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .center_y()
        .gap(space::S4)
        .h(26.0)
        .child(
            text(label)
                .font(body_style())
                .color(c(p.text_faint))
                .w(52.0),
        )
        .child(
            row()
                .key("v")
                .center_y()
                .grow(1.0)
                .h(24.0)
                .px(space::S3)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .border(1.0, if focused { c(p.accent) } else { crate::clear() })
                .child(text(value).font(ui_style()).color(c(p.text))),
        )
}
