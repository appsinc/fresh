//! Settings: six sections behind one left-hand nav.
//!
//! # Why a nav and not a long page
//!
//! The six things a person comes here for have nothing to do with each other
//! — who you are, who is in the team, what it costs, how an agent connects,
//! how it looks, what the keys do. A single scrolling page makes every one of
//! them something you hunt for, and the artboards (D-61 … D-63) already show
//! a nav. This is that, with three sections the artboards did not draw.
//!
//! # Shortcuts is a dialog, not a section
//!
//! Clicking **Shortcuts** opens the keyboard reference over whatever is
//! behind it, and `⌘/` opens the same thing from anywhere. A list of keys is
//! something you consult *while* doing something else; a page you have to
//! navigate away to read is a page you read once and never again. It still
//! appears in the nav, because a person looking for the shortcuts looks in
//! Settings — the nav is where they find out the dialog exists.
//!
//! # One module per section
//!
//! Each section owns its own file. They do not share state beyond `State`,
//! and none of them knows the others exist — the only thing here is which one
//! is showing.

pub(crate) mod account;
pub(crate) mod actions;
pub(crate) mod agent;
pub(crate) mod appearance;
pub(crate) mod plan;
pub(crate) mod shortcuts;
pub(crate) mod team;

use rune::{El, col, row, text};
use ui::c;
use ui::control::{label_style, page_style, title_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::State;

/// Which section of settings is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tab {
    #[default]
    Account,
    Team,
    Plan,
    Agent,
    Appearance,
    /// Not a page: selecting it opens the shortcuts dialog and leaves the
    /// section behind it as it was.
    Shortcuts,
}

impl Tab {
    /// Every tab, in the order the nav lists them.
    pub(crate) const ALL: [Self; 6] = [
        Self::Account,
        Self::Team,
        Self::Plan,
        Self::Agent,
        Self::Appearance,
        Self::Shortcuts,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::Team => "Team",
            Self::Plan => "Plan & billing",
            Self::Agent => "Agent",
            Self::Appearance => "Appearance",
            Self::Shortcuts => "Shortcuts",
        }
    }

    /// A stable element key, so Rune keeps identity across frames.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Account => "set-account",
            Self::Team => "set-team",
            Self::Plan => "set-plan",
            Self::Agent => "set-agent",
            Self::Appearance => "set-appearance",
            Self::Shortcuts => "set-shortcuts",
        }
    }

    /// What a section needs fetched when it is opened.
    ///
    /// Here rather than in the click handler so that arriving by any route —
    /// the nav, a shortcut, a deep link later — loads the same thing. Public
    /// because it is also run when the workspace arrives: a section opened
    /// before `/me` answered has nothing to fetch *with*, and without a
    /// second attempt it stays empty for the rest of the session.
    pub(crate) fn load(s: &mut State, tab: Self) {
        tab.on_open(s);
    }

    fn on_open(self, s: &mut State) {
        match self {
            Self::Team => {
                s.load_members();
                s.load_invitations();
            }
            Self::Plan => s.load_billing(),
            _ => {}
        }
    }
}

/// The settings screen: nav on the left, one section on the right.
pub(crate) fn view(s: &State, p: Palette) -> El {
    row()
        .key("settings")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(space::S9)
        .child(nav(s, p))
        .child(
            // **The section scrolls; the nav does not.** Agent and Team are
            // both taller than a short window, and a nav that scrolled away
            // with its own section is a nav you have to scroll back up to
            // use. One child, because that is what a Rune viewport wants.
            col()
                .key("set-body")
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                // **The measure is on the content, not on the viewport.**
                // A column that both grows to fill a wide window and caps its
                // own width is asking layout for two contradictory things,
                // and growth wins — which is how a settings page ends up
                // with 150-character lines nobody can read.
                .child(
                    col()
                        .key("set-col")
                        .w_full()
                        .max_w(680.0)
                        .gap(space::S5)
                        // **Errors appear here or nowhere.** The dashboard
                        // shows `trouble` in its heading; Settings replaced
                        // that heading, so a refused invitation failed in
                        // silence — the button did nothing and the reason
                        // was on a screen nobody was looking at.
                        .child(trouble(s, p))
                        .child(section(s, p)),
                ),
        )
}

/// The section list.
fn nav(s: &State, p: Palette) -> El {
    let mut list = col().key("set-nav").w(184.0).gap(space::S1);
    for tab in Tab::ALL {
        let on = s.settings_tab == tab && tab != Tab::Shortcuts;
        list = list.child(
            row()
                .key(tab.key())
                .role("button")
                .label(tab.label())
                .focusable(true)
                .w_full()
                .h(30.0)
                .center_y()
                .px(space::S4)
                .radius(radius::CONTROL)
                .fill(if on { c(p.well) } else { ui::clear() })
                .child(
                    text(tab.label().to_owned())
                        .font(ui_style())
                        .color(c(if on { p.text } else { p.text_dim }))
                        .grow(1.0),
                )
                // The keycap says what the row does *and* that the thing it
                // opens is reachable without coming here at all.
                .child(if tab == Tab::Shortcuts {
                    text("⌘/".to_owned())
                        .font(label_style())
                        .color(c(p.text_faint))
                } else {
                    rune::el().key("gap")
                })
                .on_press(move |st: &mut State| open(st, tab)),
        );
    }
    list
}

/// Select a tab, or open the dialog the Shortcuts row stands for.
pub(crate) fn open(s: &mut State, tab: Tab) {
    if tab == Tab::Shortcuts {
        s.shortcuts_open = true;
        return;
    }
    s.settings_tab = tab;
    tab.on_open(s);
}

fn section(s: &State, p: Palette) -> El {
    match s.settings_tab {
        Tab::Account => account::view(s, p),
        Tab::Team => team::view(s, p),
        Tab::Plan => plan::view(s, p),
        Tab::Agent => agent::view(s, p),
        // Reached only if something sets the tab directly; the nav never
        // does. Showing Appearance is the honest fallback — the dialog is
        // what Shortcuts means, and it is not a page.
        Tab::Appearance | Tab::Shortcuts => appearance::view(s, p),
    }
}

// ---- the furniture every section is built from -----------------------------

/// What went wrong, when something has. Nothing otherwise.
fn trouble(s: &State, p: Palette) -> El {
    let Some(message) = s.trouble.as_ref() else {
        return rune::el().key("set-ok");
    };
    row()
        .key("set-trouble")
        .w_full()
        .center_y()
        .gap(space::S4)
        .padding(space::S5)
        .radius(radius::CARD)
        .border(1.0, c(p.reject))
        .child(rune::icon(&ui::icon::WARNING, 14.0).color(c(p.reject)))
        .child(
            text(message.clone())
                .font(label_style())
                .color(c(p.text))
                .wrap()
                .grow(1.0),
        )
}

/// A section's heading.
pub(crate) fn heading(key: &str, title: &str, p: Palette) -> El {
    text(title.to_owned())
        .key(key)
        .font(page_style())
        .color(c(p.text))
}

/// A titled group of rows, with a hairline under the title.
pub(crate) fn group(key: &str, title: &str, p: Palette, rows: Vec<El>) -> El {
    let mut panel = col().key(key).w_full().gap(space::S2).child(
        text(title.to_owned())
            .font(title_style())
            .color(c(p.text))
            .mb(space::S2),
    );
    for row in rows {
        panel = panel.child(row);
    }
    panel
}

/// One row: a label above a value, and whatever control acts on it.
///
/// The shape the artboards use, and the reason the sections read as one
/// screen rather than six — a settings page is mostly this row.
pub(crate) fn field(key: &str, label: &str, value: &str, p: Palette, action: Option<El>) -> El {
    let mut line = row()
        .key(key)
        .w_full()
        .min_h(56.0)
        .center_y()
        .gap(space::S5)
        .py(space::S3)
        .child(
            col()
                .key("v")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(label.to_owned())
                        .font(label_style())
                        .color(c(p.text_faint)),
                )
                .child(text(value.to_owned()).font(ui_style()).color(c(p.text))),
        );
    if let Some(action) = action {
        line = line.child(action);
    }
    line
}

/// The hairline between two rows.
pub(crate) fn rule(key: &str, p: Palette) -> El {
    rune::el().key(key).w_full().h(1.0).fill(c(p.line))
}

/// A line of explanation under a control.
pub(crate) fn note(key: &str, body: &str, p: Palette) -> El {
    text(body.to_owned())
        .key(key)
        .font(label_style())
        .color(c(p.text_dim))
        .wrap()
}
