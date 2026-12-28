//! The dashboard's rail: the person, search, where you are, and the workspace.
//!
//! Split from [`crate::home`] at the 800-line cap. The seam is a real one —
//! everything here is *navigation*, and everything left there is the list being
//! navigated to.
//!
//! It follows `D-07 · Recents · List view` for the rows and
//! `D-06a · Workspace switcher` for the menu. Two things in it are worth
//! knowing before changing them:
//!
//! **Search is a rail row, not a header button.** The artboard draws it as a
//! well with `⌘F` on the right, directly under the account. Pressing it starts
//! typing and the term replaces the placeholder, so one control is both the
//! affordance and the field.
//!
//! **The icon lane is fixed at 16px whether or not an icon is drawn.** Every
//! label in the artboard starts on the same vertical line, and a row that
//! shifted its text when an icon was missing would be visible immediately.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::rail;
use ui::control::{Emphasis, body_style, button, label_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::State;
use crate::manage::{Prompt, Shelf};
use crate::screens::dashboard;

/// The rail: the person, search, where you are, and the workspace.
pub(crate) fn side(s: &State, person: &str, workspace: &str, p: Palette) -> El {
    let mut sections = vec![account(person, p), search_row(s, p)];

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
                    s.shelf == Shelf::Files && s.project.is_none() && s.found.is_none(),
                    p,
                )
                .on_press(|st: &mut State| {
                    st.shelf = Shelf::Files;
                    st.project = None;
                    st.found = None;
                    st.selection = None;
                }),
            )
            .child(
                nav_row(
                    "n-archive",
                    "Archive",
                    &ui::icon::ARCHIVE,
                    s.shelf == Shelf::Archive,
                    p,
                )
                .on_press(|st: &mut State| {
                    st.shelf = Shelf::Archive;
                    st.found = None;
                    st.selection = None;
                    // Read on arrival: the trash is the one list a person
                    // opens expecting it to be current.
                    st.load_archive();
                }),
            ),
    );
    sections.push(el().key("rule").w_full().h(1.0).fill(c(p.line)));
    sections.push(team_header(s, workspace, p));
    if s.switcher {
        sections.push(switcher(s, p));
    }
    sections.push(projects(s, p));
    rail(p, sections)
}

/// The account chip. The chevron opens the only thing behind it: sign out.
fn account(person: &str, p: Palette) -> El {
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
        .child(
            button("signout", "Sign out", Emphasis::Ghost, p)
                .on_press(|st: &mut State| st.sign_out()),
        )
}

/// Search, as the artboard draws it: a well with the shortcut on the right.
///
/// Pressing it starts typing; the term replaces the placeholder, so the one
/// control is both the affordance and the field.
fn search_row(s: &State, p: Palette) -> El {
    let searching = s.prompt.as_ref().is_some_and(Prompt::live);
    let term = s.found.as_ref().map(|(t, _)| t.clone()).unwrap_or_default();
    let shown = if searching {
        s.typed.clone()
    } else {
        term.clone()
    };
    let empty_term = shown.is_empty();

    row()
        .key("search")
        .w_full()
        .h(28.0)
        .center_y()
        .gap(space::S3)
        .px(space::S4)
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
///
/// The icon lane is fixed so every label starts on the same vertical line —
/// the artboard's rows all do, and a row whose icon is missing must not shift
/// its text.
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

/// The workspace, and the control that changes it (D-089).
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
        .child(
            text(if s.switcher { "Close" } else { "Switch" }.to_owned())
                .font(label_style())
                .color(c(p.text_faint)),
        )
        .on_press(|st: &mut State| {
            st.switcher = !st.switcher;
            if st.switcher {
                // Re-read on opening: a workspace made in the browser since
                // launch should be in the list the first time it is looked at.
                st.load_memberships();
            }
        })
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

    menu.child(el().key("rule").w_full().h(1.0).fill(c(p.line)))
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

/// The projects, and the way to make one.
fn projects(s: &State, p: Palette) -> El {
    let mut list = col().key("projects").w_full().gap(space::S1).child(
        nav_row(
            "all",
            "All files",
            &ui::icon::FOLDER,
            s.shelf == Shelf::Files && s.project.is_none() && s.found.is_none(),
            p,
        )
        .on_press(|st: &mut State| {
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

/// `owner` → `Owner`. The stored word, as a person reads it.
fn role_word(role: &str) -> String {
    let mut chars = role.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}
