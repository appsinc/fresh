//! The dashboard's rail, ported from the artboard.
//!
//! Split from [`crate::home`] at the 800-line cap. The seam is a real one —
//! everything here is *navigation*, and everything left there is the list being
//! navigated to.
//!
//! # Every number here comes from the design
//!
//! `D-12 · Archive · Dark`'s rail, read with `get_jsx`: the rail is 240 wide
//! with 8px of padding and a 2px rhythm, the account row is 36 high with 4px
//! inset, search is a 28-high well with `radius-card` and a `line-strong`
//! border, and every nav row is 30 high with `radius-card`, an 8px gap and a
//! 16px icon lane. Spacing, radius and container tokens in `crates/ui` match
//! Paper's one for one, so those are copied literally. **Type is the one thing
//! that is not**: the Rust ramp is a size up from Paper's (`UI` is 13 against
//! 11), because a 9px label that reads on a 1440-wide artboard does not read
//! on a real screen at arm's length.
//!
//! # Two things that are easy to get wrong
//!
//! **The icon lane is fixed at 16px whether or not an icon is drawn.** Every
//! label in the artboard starts on the same vertical line, and a row that
//! shifted its text when an icon was missing would be visible immediately.
//!
//! **Search is a rail row, not a header button**, and the `⌘F` it advertises
//! is really bound (`crate::navigate`). A label promising a shortcut that does
//! nothing is the dead control D-088 exists to forbid, and this file shipped
//! one for exactly as long as it took somebody to look.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::rail_docked;
use ui::control::{Emphasis, body_style, button, label_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::manage::{Menu, Prompt, Shelf};
use crate::screens::dashboard;
use crate::{Place, State};

/// Where the home page lives, for the `Learn` row.
const LEARN_URL: &str = "https://freshdesign.ai";

/// The rail: the person, search, where you are, and the workspace.
pub(crate) fn side(s: &State, person: &str, workspace: &str, p: Palette) -> El {
    let mut sections = vec![
        // **The workspace first.** It is the thing every other row is scoped
        // to, and a rail that named the person first put the one global fact
        // above the one that changes what the list below it contains.
        switcher_trigger(s, workspace, p),
        search_row(s, p),
    ];

    sections.push(
        col()
            .key("nav")
            .w_full()
            .gap(space::S1)
            .child(
                nav_row(
                    "n-recents",
                    "Recents",
                    &ui::icon::RECENT,
                    s.place == Place::Dashboard && s.shelf == Shelf::Recents && s.found.is_none(),
                    p,
                )
                .on_press(|st: &mut State| {
                    st.place = Place::Dashboard;
                    st.shelf = Shelf::Recents;
                    st.project = None;
                    st.found = None;
                    st.selection = None;
                }),
            )
            .child(learn_row(p)),
    );

    sections.push(
        el().key("rule")
            .w_full()
            .h(1.0)
            .my(space::S4)
            .mx(space::S2)
            .fill(c(p.line)),
    );
    sections.push(projects(s, p));
    sections.push(
        nav_row(
            "n-archive",
            "Archive",
            &ui::icon::ARCHIVE,
            s.shelf == Shelf::Archive,
            p,
        )
        .on_press(|st: &mut State| {
            st.place = Place::Dashboard;
            st.shelf = Shelf::Archive;
            st.found = None;
            st.selection = None;
            // Read on arrival: the trash is the one list a person opens
            // expecting it to be current.
            st.load_archive();
        }),
    );
    // D-06's team section closes with Settings: the row that reaches the
    // account and workspace pages without a trip through the menu.
    sections.push(
        nav_row(
            "n-settings",
            "Settings",
            &ui::icon::SETTINGS,
            s.place == Place::Settings,
            p,
        )
        .on_press(|st: &mut State| {
            st.place = Place::Settings;
            st.menu = None;
            st.selection = None;
        }),
    );
    // **The foot is a second list, not the tail of this one.** Everything
    // above scrolls when the window is short or the workspace is large;
    // nothing below it ever does. See `chrome::rail_docked` — a spacer here
    // is what pushed signing out off the bottom edge of the window.
    let mut foot = Vec::new();
    if s.invite_card {
        foot.push(invite_card(p));
    }
    // **The person last.** Settings and signing out are the two things you do
    // least often, and macOS puts the account at the bottom of a sidebar for
    // the same reason every other tool does.
    foot.push(account(s, person, p));
    foot.push(footer(p));

    rail_docked(p, sections, foot)
}

/// The person, at the foot of the rail. Opens [`Menu::Account`] above itself.
fn account(s: &State, person: &str, p: Palette) -> El {
    let open = matches!(s.menu, Some(Menu::Account));
    row()
        .key("acct")
        .w_full()
        .h(36.0)
        .center_y()
        .gap(space::S4)
        .px(space::S3)
        .mt(space::S4)
        .radius(radius::CARD)
        .fill(if open { c(p.raised) } else { ui::clear() })
        .child(
            row()
                .key("av")
                .center()
                .size(24.0, 24.0)
                .radius(radius::PILL)
                .fill(c(p.accent))
                .child(
                    text(dashboard::initials(person))
                        .font(label_style())
                        .color(c(p.on_accent)),
                ),
        )
        .child(
            text(person.to_owned())
                .font(ui_style())
                .color(c(p.text))
                .grow(1.0),
        )
        // Points the way the menu opens. A chevron that pointed down at a
        // menu which rises is a small lie the eye catches before the mind.
        .child(row().key("chev").center().size(10.0, 10.0).child(
            rune::icon(&ui::icon::CHEVRON_UP, 10.0).color(c(if open {
                p.text
            } else {
                p.text_faint
            })),
        ))
        .on_press(|st: &mut State| st.toggle_menu(Menu::Account))
}

/// Search, as the artboard draws it: a well with the shortcut on the right.
///
/// **It is the same field the dialogs use, once it is live.** A second input
/// model for the one box people type in most is the thing that would drift.
fn search_row(s: &State, p: Palette) -> El {
    let searching = s.prompt.as_ref().is_some_and(Prompt::live);
    let shell = row()
        .key("search")
        .w_full()
        .h(28.0)
        .center_y()
        .gap(7.0)
        .px(space::S4)
        .mt(space::S1)
        .mb(space::S4)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(if searching { p.accent } else { p.line_strong }))
        .child(rune::icon(&ui::icon::SEARCH, 13.0).color(c(p.text_faint)));

    if searching {
        return shell
            .child(
                ui::control::input(&s.prompt_field, "Part of a name", p)
                    .key("search-input")
                    .on_edit(|st: &mut State| &mut st.prompt_field)
                    .on_submit(|st: &mut State, _| st.commit()),
            )
            .child(
                text("esc".to_owned())
                    .font(label_style())
                    .color(c(p.text_faint)),
            );
    }

    // Not searching: the term that produced the list on screen, so the box
    // still says what the content below it is filtered by.
    let term = s.found.as_ref().map(|(t, _)| t.clone()).unwrap_or_default();
    let empty = term.is_empty();
    shell
        .child(
            text(if empty { "Search".to_owned() } else { term })
                .font(body_style())
                .color(c(if empty { p.text_faint } else { p.text }))
                .grow(1.0),
        )
        .child(
            text("\u{2318}F".to_owned())
                .font(label_style())
                .color(c(p.text_faint)),
        )
        .on_press(|st: &mut State| st.ask(Prompt::Search))
}

/// One rail row: a 16px icon lane and a label, selected or not.
fn nav_row(key: &str, label: &str, icon: &'static rune::Icon, on: bool, p: Palette) -> El {
    let fg = if on { p.text } else { p.text_dim };
    row()
        .key(key)
        .w_full()
        .h(30.0)
        .center_y()
        .gap(space::S4)
        .px(space::S4)
        .radius(radius::CARD)
        .fill(if on { c(p.raised) } else { ui::clear() })
        .child(
            row()
                .key("ic")
                .center()
                .size(16.0, 16.0)
                .child(rune::icon(icon, 16.0).color(c(fg))),
        )
        .child(
            text(label.to_owned())
                .font(ui_style())
                .color(c(fg))
                .grow(1.0),
        )
}

/// `Learn`, with the artboard's accent dot. It opens the site in the browser,
/// which is the only `Learn` that exists — a row that did nothing would be the
/// dead control D-088 forbids.
fn learn_row(p: Palette) -> El {
    nav_row("n-learn", "Learn", &ui::icon::LEARN, false, p)
        .child(
            el().key("dot")
                .size(6.0, 6.0)
                .radius(radius::PILL)
                .fill(c(p.accent)),
        )
        .on_press(|_st: &mut State| {
            let _ = std::process::Command::new("open").arg(LEARN_URL).status();
        })
}

/// The workspace, its plan, and the control that changes it (D-089).
///
/// Keyed `team`, because [`crate::menus::workspace`] anchors to that key —
/// the popover follows the row wherever layout puts it rather than to a
/// number typed twice.
fn switcher_trigger(s: &State, workspace: &str, p: Palette) -> El {
    let open = matches!(s.menu, Some(Menu::Workspace));
    row()
        .key("team")
        .w_full()
        .h(36.0)
        .center_y()
        .gap(space::S4)
        .px(space::S3)
        .radius(radius::CARD)
        .fill(if open { c(p.raised) } else { ui::clear() })
        // **The one coloured thing in the rail.** See `brand::FRESH`.
        .child(
            row()
                .key("mark")
                .center()
                .size(16.0, 16.0)
                .child(rune::icon(&crate::brand::FRESH, 16.0)),
        )
        .child(
            text(workspace.to_owned())
                .font(ui_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(plan_chip(s, p))
        // A bordered control rather than a bare chevron: it is the affordance
        // the reference puts here, and it reads as "this swaps" where a
        // chevron alone reads as "this expands".
        .child(
            row()
                .key("switch")
                .center()
                .size(20.0, 20.0)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .border(1.0, c(p.line_strong))
                .child(rune::icon(&ui::icon::SWITCH, 10.0).color(c(p.text_dim))),
        )
        .on_press(|st: &mut State| {
            st.toggle_menu(Menu::Workspace);
            if matches!(st.menu, Some(Menu::Workspace)) {
                // Re-read on opening: a workspace made elsewhere since launch
                // should be in the list the first time it is looked at.
                st.load_memberships();
            }
        })
}

/// The plan, as the artboard's solid accent chip.
///
/// It says what `/me` reports rather than a constant: a free workspace that
/// claimed `PRO` would be the same lie as a shortcut that does nothing.
fn plan_chip(s: &State, p: Palette) -> El {
    let label = s
        .workspace
        .me
        .plan
        .clone()
        .unwrap_or_else(|| "Free".to_owned());
    row()
        .key("plan")
        .center()
        .h(18.0)
        .px(space::S3)
        // `radius-control`, not a pill: `get_computed_styles` on the artboard's
        // chip reports 4px. A pill reads as a status dot and this is a label.
        .radius(radius::CONTROL)
        .fill(c(p.accent))
        .child(
            text(label.to_uppercase())
                .font(label_style())
                .color(c(p.on_accent)),
        )
}

/// `Files` — all of them.
///
/// **The projects are not here any more.** They live in the content as
/// folder cards, where Paper puts them and where there is room to show how
/// many files are in one. A rail that listed every project grew a scrollbar
/// at about eight of them and pushed the account off the bottom.
fn projects(s: &State, p: Palette) -> El {
    nav_row(
        "all",
        "Files",
        &ui::icon::FOLDER,
        s.place == Place::Dashboard
            && s.shelf == Shelf::Files
            && s.project.is_none()
            && s.found.is_none(),
        p,
    )
    .on_press(|st: &mut State| {
        st.place = Place::Dashboard;
        st.shelf = Shelf::Files;
        st.project = None;
        st.found = None;
        st.selection = None;
    })
}

/// The artboard's invite card. The button opens D-14, which is where members
/// and seats live — this is the door to it, not a second copy of it.
fn invite_card(p: Palette) -> El {
    col()
        .key("invite")
        .w_full()
        .gap(space::S4)
        .mt(14.0)
        .padding(space::S5)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(
            row().key("t").w_full().gap(space::S3).child(
                text("Collaborate with your team".to_owned())
                    .font(body_style())
                    .color(c(p.text))
                    .grow(1.0),
            ),
        )
        .child(
            text("Invite your teammates to design, review and ship in one place.".to_owned())
                .font(label_style())
                .color(c(p.text_dim))
                .wrap(),
        )
        .child(
            button("invite-btn", "Invite members", Emphasis::Secondary, p)
                .w_full()
                .on_press(|st: &mut State| {
                    // Settings → Team is where a workspace is managed now,
                    // so the card opens that rather than a sheet of its own.
                    st.place = Place::Settings;
                    crate::settings::open(st, crate::settings::Tab::Team);
                    // Read on arrival, so the sheet never shows a stale list.
                }),
        )
}

/// The rail footer, as drawn.
fn footer(p: Palette) -> El {
    row()
        .key("rail-footer")
        .w_full()
        .center_y()
        .gap(space::S4)
        .pl(space::S4)
        .child(
            text("What's new".to_owned())
                .font(label_style())
                .color(c(p.text_faint))
                .on_press(|_st: &mut State| {
                    let _ = std::process::Command::new("open").arg(LEARN_URL).status();
                }),
        )
        .child(
            text("·".to_owned())
                .font(label_style())
                .color(c(p.text_faint)),
        )
        .child(
            text("Feedback".to_owned())
                .font(label_style())
                .color(c(p.text_faint))
                .on_press(|_st: &mut State| {
                    let _ = std::process::Command::new("open")
                        .arg("mailto:hello@freshdesign.ai?subject=Feedback")
                        .status();
                }),
        )
}

/// `owner` → `Owner`. The stored word, as a person reads it.
pub(crate) fn role_word(role: &str) -> String {
    let mut chars = role.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Which of the rail's three panels is showing.
///
/// D-16 draws three tabs. Design and Components are real; Theme is D-27 and
/// is still dimmed, because a tab that opens an empty panel is worse than one
/// that says it is not built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum RailTab {
    #[default]
    Design,
    Components,
    Theme,
}

/// A foldable section of the rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Section {
    Pages,
    Layers,
}
