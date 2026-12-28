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
use ui::chrome::rail;
use ui::control::{Emphasis, body_style, button, label_style, title_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::manage::{Prompt, Shelf};
use crate::screens::dashboard;
use crate::{Place, State};

/// Where the home page lives, for the `Learn` row.
const LEARN_URL: &str = "https://freshdesign.ai";

/// The rail: the person, search, where you are, and the workspace.
pub(crate) fn side(s: &State, person: &str, workspace: &str, p: Palette) -> El {
    let mut sections = vec![account(s, person, p), search_row(s, p)];
    if s.account_menu {
        sections.push(account_menu(p));
    }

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
    sections.push(team_header(s, workspace, p));
    if s.switcher {
        sections.push(switcher(s, p));
    }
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
    sections.push(
        nav_row(
            "n-settings",
            "Settings",
            &ui::icon::SETTINGS,
            s.place == Place::Settings,
            p,
        )
        .on_press(|st: &mut State| st.place = Place::Settings),
    );
    sections.push(invite_card(p));
    // Pushes the footer to the bottom, as the artboard's spacer does.
    sections.push(el().key("spacer").w_full().grow(1.0));
    sections.push(footer(p));

    rail(p, sections)
}

/// The account chip: avatar, name, and a disclosure that opens sign-out.
fn account(s: &State, person: &str, p: Palette) -> El {
    row()
        .key("acct")
        .w_full()
        .h(36.0)
        .center_y()
        .gap(space::S4)
        .px(space::S2)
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
        .child(row().key("chev").center().size(10.0, 10.0).child(
            rune::icon(&ui::icon::CHEVRON, 10.0).color(c(if s.account_menu {
                p.text
            } else {
                p.text_faint
            })),
        ))
        .on_press(|st: &mut State| {
            st.account_menu = !st.account_menu;
            st.switcher = false;
        })
}

/// What the account chevron reveals. One real action, so one row.
fn account_menu(p: Palette) -> El {
    col()
        .key("acct-menu")
        .w_full()
        .gap(space::S1)
        .padding(space::S2)
        .radius(radius::CARD)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(
            row()
                .key("signout")
                .w_full()
                .h(28.0)
                .center_y()
                .gap(space::S4)
                .px(space::S3)
                .radius(radius::CONTROL)
                .child(
                    text("Sign out".to_owned())
                        .font(ui_style())
                        .color(c(p.text))
                        .grow(1.0),
                )
                .on_press(|st: &mut State| st.sign_out()),
        )
}

/// Search, as the artboard draws it: a well with the shortcut on the right.
fn search_row(s: &State, p: Palette) -> El {
    let searching = s.prompt.as_ref().is_some_and(Prompt::live);
    let term = s.found.as_ref().map(|(t, _)| t.clone()).unwrap_or_default();
    let shown = if searching { s.typed.clone() } else { term };
    let empty_term = shown.is_empty();

    row()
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
        .child(rune::icon(&ui::icon::SEARCH, 13.0).color(c(p.text_faint)))
        .child(
            text(if empty_term {
                "Search".to_owned()
            } else {
                shown
            })
            .font(body_style())
            .color(c(if empty_term { p.text_faint } else { p.text }))
            .grow(1.0),
        )
        .child(
            text(if searching { "esc" } else { "⌘F" }.to_owned())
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
fn team_header(s: &State, workspace: &str, p: Palette) -> El {
    row()
        .key("team")
        .w_full()
        .h(28.0)
        .center_y()
        .gap(space::S4)
        .px(space::S4)
        .child(
            row()
                .key("ic")
                .center()
                .size(16.0, 16.0)
                .child(rune::icon(&ui::icon::TEAM, 16.0).color(c(p.text))),
        )
        .child(
            text(workspace.to_owned())
                .font(ui_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(plan_chip(s, p))
        .child(row().key("chev").center().size(10.0, 10.0).child(
            rune::icon(&ui::icon::CHEVRON, 10.0).color(c(if s.switcher {
                p.text
            } else {
                p.text_faint
            })),
        ))
        .on_press(|st: &mut State| {
            st.switcher = !st.switcher;
            st.account_menu = false;
            if st.switcher {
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
        .radius(radius::PILL)
        .fill(c(p.accent))
        .child(
            text(label.to_uppercase())
                .font(label_style())
                .color(c(p.on_accent)),
        )
}

/// **D-06a** — every workspace this person belongs to, and a new one.
fn switcher(s: &State, p: Palette) -> El {
    let current = s.workspace.me.workspace.clone().unwrap_or_default();
    let mut menu = col()
        .key("switcher")
        .w_full()
        .gap(space::S1)
        .padding(space::S2)
        .radius(radius::CARD)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong));

    for membership in &s.memberships {
        let id = membership.id.clone();
        let on = membership.name == current;
        menu = menu.child(
            row()
                .key(&membership.id)
                .w_full()
                .h(28.0)
                .center_y()
                .gap(space::S4)
                .px(space::S3)
                .radius(radius::CONTROL)
                .fill(if on { c(p.well) } else { ui::clear() })
                // A fixed lane whether or not the tick is drawn, so the names
                // line up — the one thing a switcher must get right.
                .child(row().key("tick").center().size(14.0, 14.0).child(if on {
                    rune::icon(&ui::icon::CONFIRM, 14.0).color(c(p.accent))
                } else {
                    el().key("gap").size(14.0, 14.0)
                }))
                .child(
                    text(membership.name.clone())
                        .font(ui_style())
                        .color(c(if on { p.text } else { p.text_dim }))
                        .grow(1.0),
                )
                .child(
                    text(role_word(&membership.role))
                        .font(label_style())
                        .color(c(p.text_faint)),
                )
                .on_press(move |st: &mut State| {
                    if on {
                        st.switcher = false;
                    } else {
                        st.switch_workspace(id.clone());
                    }
                }),
        );
    }

    menu.child(
        el().key("rule")
            .w_full()
            .h(1.0)
            .my(3.0)
            .mx(space::S3)
            .fill(c(p.line)),
    )
    .child(
        row()
            .key("ws-new")
            .w_full()
            .h(28.0)
            .center_y()
            .gap(space::S4)
            .px(space::S3)
            .radius(radius::CONTROL)
            .child(
                row()
                    .key("ic")
                    .center()
                    .size(14.0, 14.0)
                    .child(rune::icon(&ui::icon::ADD, 14.0).color(c(p.accent))),
            )
            .child(
                text("New workspace".to_owned())
                    .font(ui_style())
                    .color(c(p.accent))
                    .grow(1.0),
            )
            .on_press(|st: &mut State| st.ask(Prompt::NewWorkspace)),
    )
}

/// `Files`, then the projects inside it, then the way to make one.
fn projects(s: &State, p: Palette) -> El {
    let mut list = col().key("projects").w_full().gap(space::S1).child(
        nav_row(
            "all",
            "Files",
            &ui::icon::FOLDER,
            s.shelf == Shelf::Files && s.project.is_none() && s.found.is_none(),
            p,
        )
        .on_press(|st: &mut State| {
            st.place = Place::Dashboard;
            st.shelf = Shelf::Files;
            st.project = None;
            st.found = None;
        }),
    );

    for project in &s.workspace.projects {
        let id = project.id.clone();
        let rename = project.id.clone();
        let delete = project.id.clone();
        let on = s.shelf == Shelf::Files && s.project.as_deref() == Some(project.id.as_str());
        list = list.child(
            nav_row(&project.id, &project.name, &ui::icon::FOLDER, on, p).on_press(
                move |st: &mut State| {
                    st.place = Place::Dashboard;
                    st.shelf = Shelf::Files;
                    st.project = Some(id.clone());
                    st.found = None;
                },
            ),
        );
        // A project's actions appear under the project it is filtered to —
        // the rail has no room for three buttons on every row, and the open
        // one is the only one they could apply to.
        if on {
            list = list.child(
                row()
                    .key(format!("pa-{}", project.id))
                    .w_full()
                    .gap(space::S2)
                    .px(space::S8)
                    .child(button("pa-rename", "Rename", Emphasis::Ghost, p).on_press(
                        move |st: &mut State| st.ask(Prompt::RenameProject(rename.clone())),
                    ))
                    .child(
                        button("pa-delete", "Delete", Emphasis::Ghost, p)
                            .on_press(move |st: &mut State| st.delete_project(delete.clone())),
                    ),
            );
        }
    }

    list.child(
        row()
            .key("new-project")
            .w_full()
            .h(30.0)
            .center_y()
            .gap(space::S4)
            .px(space::S4)
            .radius(radius::CARD)
            .child(
                row()
                    .key("ic")
                    .center()
                    .size(16.0, 16.0)
                    .child(rune::icon(&ui::icon::ADD, 14.0).color(c(p.text_faint))),
            )
            .child(
                text("New project".to_owned())
                    .font(ui_style())
                    .color(c(p.text_faint))
                    .grow(1.0),
            )
            .on_press(|st: &mut State| st.ask(Prompt::NewProject)),
    )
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
                text("Add members to your team".to_owned())
                    .font(body_style())
                    .color(c(p.text))
                    .grow(1.0),
            ),
        )
        .child(
            text("Better with others. Invite your colleagues to collaborate.".to_owned())
                .font(label_style())
                .color(c(p.text_dim))
                .wrap(),
        )
        .child(
            button("invite-btn", "Invite members", Emphasis::Secondary, p)
                .w_full()
                .on_press(|st: &mut State| {
                    st.place = Place::Invite;
                    // Read on arrival, so the sheet never shows a stale list.
                    st.load_members();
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

/// The heading style, re-exported so `home` draws the same title the artboard
/// does without importing the whole control module twice.
pub(crate) fn heading_style() -> rune::TextStyle {
    title_style()
}
