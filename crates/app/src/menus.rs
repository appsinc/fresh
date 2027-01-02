//! Every overlay the dashboard opens: the two rail popovers and the four
//! context menus.
//!
//! # They are built here and mounted at the screen root
//!
//! A popover drawn inside the rail would be laid out by the rail's flex column
//! — it would push the rows below it down, which is what the first version did
//! and what the design review rejected. `El::anchored` takes the element out of
//! flow and positions it against a *keyed* element, flipping when it will not
//! fit and staying inside the window, so the popover follows its trigger
//! without either knowing the other's coordinates. The anchor is the key, which
//! is why `rail.rs` keys its two trigger rows `team` and `acct`.
//!
//! A context menu uses `El::anchored_rect` instead, against the zero-sized rect
//! of the point it was opened at: a menu that opened anywhere but under the
//! cursor feels broken however right its contents are.
//!
//! # Every item runs
//!
//! D-088 forbids a control that does nothing, and a menu is the easiest place
//! to break that rule because an item costs one line. So an action the API
//! cannot serve is **left out** rather than drawn dim: *Move to* lists only the
//! projects the file is not already in, and the archive's menu has one item
//! because restoring is the only thing you can do to a deleted file.

use rune::{Align, El, Side, col, row, text};
use ui::c;
use ui::control::{label_style, ui_style};
use ui::menu;
use ui::tokens::{Palette, radius, space};

use crate::State;
use crate::keys::Action;
use crate::manage::{At, Menu, Prompt, Shelf};
use crate::rail::role_word;
use crate::screens::dashboard;

/// The gap between a popover and the row it belongs to.
const GAP: f32 = 6.0;

/// The open overlay, positioned, or `None` when nothing is open.
///
/// One function so `home::shell` has one thing to mount, and so the rule that
/// only one menu is open at a time stays a property of [`Menu`] rather than
/// something six callers each have to honour.
pub(crate) fn open(s: &State, p: Palette) -> Option<El> {
    let menu = s.menu.clone()?;
    let body = match &menu {
        Menu::Workspace => workspace(s, p).anchored("team", Side::Bottom, Align::Start, GAP),
        Menu::Account => account(s, p).anchored("acct", Side::Top, Align::Start, GAP),
        Menu::File(id, at) => at.place(render("m-file", id, &plan(s, &menu), p)),
        Menu::Project(id, at) => at.place(render("m-project", id, &plan(s, &menu), p)),
        Menu::Background(at) => at.place(render("m-bg", "", &plan(s, &menu), p)),
        Menu::Archived(id, at) => at.place(render("m-archived", id, &plan(s, &menu), p)),
    };
    // Click-outside and Escape, from Rune rather than from a backdrop of our
    // own: a full-window catcher would also swallow the hover of whatever is
    // under it, and this one does not.
    Some(
        body.modal(true, |st: &mut State| st.menu = None)
            .on_escape(|st: &mut State, _| st.menu = None),
    )
}

// --- the rail's two popovers --------------------------------------------

/// **D-06a** — every workspace this person belongs to, and a new one.
fn workspace(s: &State, p: Palette) -> El {
    let current = s.workspace.me.workspace.clone().unwrap_or_default();
    let needle = s.workspace_filter.text.trim().to_lowercase();
    let mut items = vec![find_field(s, p), menu::rule("r0", p)];

    let matching = s
        .memberships
        .iter()
        .filter(|m| needle.is_empty() || m.name.to_lowercase().contains(&needle));
    for membership in matching {
        let id = membership.id.clone();
        let on = membership.name == current;
        items.push(
            menu::item_checked(
                &membership.id,
                &membership.name,
                &role_word(&membership.role),
                on,
                p,
            )
            .on_press(move |st: &mut State| {
                if on {
                    st.menu = None;
                } else {
                    st.switch_workspace(id.clone());
                }
            }),
        );
    }

    if !needle.is_empty()
        && !s
            .memberships
            .iter()
            .any(|m| m.name.to_lowercase().contains(&needle))
    {
        items.push(menu::item("ws-none", "No workspace matches", p));
    }
    items.push(menu::rule("r1", p));
    items.push(
        menu::item_icon("ws-new", "New workspace", &ui::icon::ADD, p)
            .on_press(|st: &mut State| st.ask(Prompt::NewWorkspace)),
    );
    items.push(menu::pad("pad"));
    menu::surface("switcher", p, items)
}

/// The popover's own filter. Flush to the edge with a rule under it, so it
/// reads as a header rather than as the first item.
///
/// **It filters.** It shipped for an afternoon as a label that said
/// `Find workspace…` and did nothing, which is precisely the dead control
/// D-088 forbids — worse than a missing feature, because it advertises one.
fn find_field(s: &State, p: Palette) -> El {
    row()
        .key("find")
        .w_full()
        .h(36.0)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .child(
            row()
                .key("ic")
                .center()
                .size(13.0, 13.0)
                .child(rune::icon(&ui::icon::SEARCH, 13.0).color(c(p.text_faint))),
        )
        .child(
            ui::control::input(&s.workspace_filter, "Find workspace…", p)
                .key("ws-find")
                .on_edit(|st: &mut State| &mut st.workspace_filter),
        )
}

/// Who you are, then the two things you do about it.
fn account(s: &State, p: Palette) -> El {
    let name = s
        .workspace
        .me
        .name
        .clone()
        .unwrap_or_else(|| "Signed in".to_owned());
    let email = s.workspace.me.email.clone().unwrap_or_default();
    let who = row()
        .key("who")
        .w_full()
        .h(48.0)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .child(
            row()
                .key("av")
                .center()
                .size(26.0, 26.0)
                .radius(radius::PILL)
                .fill(c(p.accent))
                .child(
                    text(dashboard::initials(&name))
                        .font(label_style())
                        .color(c(p.on_accent)),
                ),
        )
        .child(
            col()
                .key("id")
                .grow(1.0)
                .gap(space::S1)
                .child(text(name).font(ui_style()).color(c(p.text)))
                .child(text(email).font(label_style()).color(c(p.text_faint))),
        );

    menu::surface(
        "acct-menu",
        p,
        vec![
            who,
            menu::rule("r0", p),
            menu::item_icon("settings", Action::Settings.label(), &ui::icon::SETTINGS, p)
                .child(
                    text(Action::Settings.keycap().to_owned())
                        .font(label_style())
                        .color(c(p.text_faint)),
                )
                .on_press(|st: &mut State| {
                    crate::manage::run(st, Action::Settings);
                }),
            menu::item_icon("signout", "Sign out", &ui::icon::LOGOUT, p)
                .on_press(|st: &mut State| st.sign_out()),
            menu::pad("pad"),
        ],
    )
}

// --- what a menu contains, decided without drawing it ------------------

/// One line of a context menu.
///
/// **The plan is separate from the drawing on purpose.** "This menu offers
/// exactly what this target supports" is the rule D-088 turns into a defect
/// when it breaks, and it is a rule about *contents* — testable here with no
/// renderer, no window and no palette. [`render`] draws this and nothing else,
/// so the two cannot drift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Item {
    /// Something the keyboard can also do; prints its key.
    Run(Action),
    /// Move the file to this project: its id, then its name.
    MoveTo(String, String),
    /// Take the file out of whatever project it is in.
    MoveOut,
    /// Bring a deleted file back.
    Restore,
    /// Make a file inside this project.
    NewFileHere,
    /// Open the Import dialog (Paper or Figma).
    Import,
    /// Rename the project.
    RenameProject,
    /// Delete the project, keeping its files.
    DeleteProject,
    /// A hairline.
    Rule,
}

impl Item {
    /// What the row says. `Rule` has no label, which is how [`render`] tells
    /// it apart without a second match.
    pub(crate) fn label(&self) -> Option<String> {
        Some(match self {
            Self::Run(a) => a.label().to_owned(),
            Self::MoveTo(_, name) => format!("Move to {name}"),
            Self::MoveOut => "Move out of project".to_owned(),
            Self::Restore => "Restore".to_owned(),
            Self::NewFileHere => "New file here".to_owned(),
            Self::Import => "Import\u{2026}".to_owned(),
            Self::RenameProject => "Rename".to_owned(),
            Self::DeleteProject => "Delete project".to_owned(),
            Self::Rule => return None,
        })
    }
}

/// Exactly what `menu` offers, given what the workspace holds.
///
/// Pure. The two rail popovers are not here: their contents are the
/// membership list and the signed-in person, neither of which is a decision.
pub(crate) fn plan(s: &State, menu: &Menu) -> Vec<Item> {
    match menu {
        Menu::Workspace | Menu::Account => Vec::new(),
        Menu::Archived(..) => vec![Item::Restore],
        Menu::Background(_) => vec![
            Item::Run(Action::NewFile),
            Item::Run(Action::NewProject),
            Item::Import,
            Item::Rule,
            Item::Run(if s.list {
                Action::GridView
            } else {
                Action::ListView
            }),
            Item::Run(Action::Refresh),
        ],
        Menu::Project(id, _) => {
            let mut items = vec![Item::NewFileHere];
            // A project the rail is showing but the workspace has forgotten —
            // mid-refresh, or deleted in another window — can still be
            // clicked. It gets the one item that cannot act on a missing row.
            if s.workspace.projects.iter().any(|pr| &pr.id == id) {
                items.push(Item::RenameProject);
                items.push(Item::Rule);
                items.push(Item::DeleteProject);
            }
            items
        }
        Menu::File(id, _) => {
            let here = crate::home::visible(s)
                .into_iter()
                .find(|f| &f.id == id)
                .and_then(|f| f.project.clone());
            let mut items = vec![Item::Run(Action::Open), Item::Run(Action::Rename)];
            // Only somewhere it is not. An item that moved a file where it
            // already is does nothing, which is the dead control D-088
            // forbids wearing a plausible label.
            let elsewhere: Vec<Item> = s
                .workspace
                .projects
                .iter()
                .filter(|pr| here.as_deref() != Some(pr.id.as_str()))
                .map(|pr| Item::MoveTo(pr.id.clone(), pr.name.clone()))
                .collect();
            if !elsewhere.is_empty() || here.is_some() {
                items.push(Item::Rule);
            }
            items.extend(elsewhere);
            if here.is_some() {
                items.push(Item::MoveOut);
            }
            items.push(Item::Rule);
            items.push(Item::Run(Action::Delete));
            items
        }
    }
}

/// Draw a plan, and nothing that is not in it.
fn render(key: &str, subject: &str, items: &[Item], p: Palette) -> El {
    let mut rows = vec![menu::pad("pad0")];
    for (i, item) in items.iter().enumerate() {
        let Some(label) = item.label() else {
            rows.push(menu::rule(&format!("r{i}"), p));
            continue;
        };
        let row_key = format!("mi{i}");
        rows.push(match item {
            Item::Run(action) => {
                let action = *action;
                menu::item_keyed(&row_key, &label, action.keycap(), p).on_press(
                    move |st: &mut State| {
                        crate::manage::run(st, action);
                    },
                )
            }
            Item::MoveTo(to, _) => {
                let (to, id) = (to.clone(), subject.to_owned());
                menu::item(&row_key, &label, p).on_press(move |st: &mut State| {
                    st.menu = None;
                    st.move_file(id.clone(), Some(to.clone()));
                })
            }
            Item::MoveOut => {
                let id = subject.to_owned();
                menu::item(&row_key, &label, p).on_press(move |st: &mut State| {
                    st.menu = None;
                    st.move_file(id.clone(), None);
                })
            }
            Item::Restore => {
                let id = subject.to_owned();
                menu::item(&row_key, &label, p).on_press(move |st: &mut State| {
                    st.menu = None;
                    st.restore_file(id.clone());
                })
            }
            Item::NewFileHere => {
                let id = subject.to_owned();
                menu::item(&row_key, &label, p).on_press(move |st: &mut State| {
                    st.menu = None;
                    st.project = Some(id.clone());
                    st.shelf = Shelf::Files;
                    st.new_file();
                })
            }
            Item::Import => menu::item(&row_key, &label, p).on_press(|st: &mut State| {
                st.menu = None;
                st.open_import();
            }),
            Item::RenameProject => {
                let id = subject.to_owned();
                menu::item_keyed(&row_key, &label, Action::Rename.keycap(), p)
                    .on_press(move |st: &mut State| st.ask(Prompt::RenameProject(id.clone())))
            }
            Item::DeleteProject => {
                let id = subject.to_owned();
                menu::item(&row_key, &label, p).on_press(move |st: &mut State| {
                    st.menu = None;
                    st.delete_project(id.clone());
                })
            }
            Item::Rule => unreachable!("a rule has no label"),
        });
    }
    rows.push(menu::pad("pad1"));
    menu::surface(key, p, rows)
}

// --- the four context menus ---------------------------------------------

/// Where a right-click opens its menu: the window point, as a zero-sized
/// rect, because `anchored_rect` positions against a rectangle.
pub(crate) const fn at(x: f32, y: f32) -> At {
    At::Point([x, y, 0.0, 0.0])
}

impl At {
    /// Position `menu` here.
    fn place(&self, menu: El) -> El {
        match self {
            Self::Point(rect) => menu.anchored_rect(*rect, Side::Bottom, Align::Start, 0.0),
            // `End` so the menu's right edge meets the button's: these
            // buttons live at the right edge of a row, and a menu opening
            // leftwards from there is the only one that fits.
            Self::Beside(key) => menu.anchored(key.clone(), Side::Bottom, Align::End, 4.0),
        }
    }
}

/// Whether the dashboard is showing the trash, which decides whether a
/// right-click on a row opens [`Menu::File`] or [`Menu::Archived`].
pub(crate) fn row_menu(s: &State, id: &str, where_: At) -> Menu {
    if s.shelf == Shelf::Archive {
        Menu::Archived(id.to_owned(), where_)
    } else {
        Menu::File(id.to_owned(), where_)
    }
}
