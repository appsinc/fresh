//! **D-06**, drawn from the workspace and wired to it.
//!
//! This is the screen, not a picture of it. It draws what `apps/api` and
//! `apps/auth` returned, and **every control on it does its job** — D-088 is
//! explicit that a dead control is worse than an absent one.
//!
//! Sign-in lands here (D-087), with the file open behind it as the second tab.
//!
//! # It follows the artboards, and that was not free
//!
//! The first version of this file invented its own controls — a `Search`
//! button in the header, a text-glyph `⋯`, an inline prompt bar — while the
//! design file already had all three answered: search is a **rail row with
//! `⌘F`**, the header carries a **two-cell view toggle**, and the list is a
//! real table with a `Name` / `Edited` head and zebra rows. The glyph was also
//! a straight breach of `AGENTS.md`, which says icons come from IconMCP and
//! never from a text character. What is here now matches
//! `D-07 · Recents · List view`, `D-12 · Archive`, `D-06a · Workspace
//! switcher` and `D-06b · File actions`.
//!
//! # Why nothing floats
//!
//! The switcher and the file actions are **inline** — the switcher takes space
//! in the rail, the actions take a bar above the list. That is how they are
//! drawn in `D-06a` and `D-06b`, and it is deliberate on both sides: a popover
//! needs stacking and hit-testing this shell has no primitive for, so a design
//! that floated would be a design we could not build.
//!
//! # What it still does not draw
//!
//! No `Edited` times and no `Shared with` avatars, both of which the artboard
//! has: the API returns neither a timestamp nor a member list. The columns are
//! there and empty rather than filled with invention — a card that makes up
//! "2 hours ago" looks finished and lies.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{tab, window_tab_bar};
use ui::control::{Emphasis, body_style, button, field, label_style, title_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::manage::{Prompt, Shelf};
use crate::rail::side;
use crate::screens::dashboard;
use crate::{Place, State, api};

/// The dashboard, as a function of state.
pub(crate) fn view(s: &State, p: Palette) -> El {
    let person = s
        .workspace
        .me
        .name
        .clone()
        .unwrap_or_else(|| "You".to_owned());
    let workspace = s
        .workspace
        .me
        .workspace
        .clone()
        .unwrap_or_else(|| "Your workspace".to_owned());

    let files = visible(s);
    let mut content = col()
        .key("content")
        .grow(1.0)
        .padding(space::S8)
        .gap(space::S5)
        .child(heading(s, p));

    // Settings and the invite sheet replace the list, keeping the rail.
    if s.place == Place::Settings {
        content = content.child(settings(s, p));
        return shell(s, &person, &workspace, content, p);
    }
    if s.place == Place::Invite {
        content = content.child(invite(s, p));
        return shell(s, &person, &workspace, content, p);
    }

    if let Some(file) = selected(s) {
        content = content.child(selection_bar(s, file, p));
    }
    if s.shelf == Shelf::Archive {
        content = content.child(retention(p));
    }
    content = content.child(if files.is_empty() {
        empty(s, p)
    } else if s.list {
        table(s, &files, p)
    } else {
        grid(s, &files, p)
    });

    shell(s, &person, &workspace, content, p)
}

/// The window around whatever the content column is showing.
///
/// Settings and the invite sheet are destinations *inside* the dashboard —
/// they keep the rail and the tab bar, because they are reached from the rail
/// and leaving them means coming back here.
fn shell(s: &State, person: &str, workspace: &str, content: El, p: Palette) -> El {
    let screen = col()
        .key("home")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(window_tab_bar(
            p,
            vec![
                tab("t-home", "Dashboard", true, p),
                tab(
                    "t-file",
                    s.file.as_ref().map_or("Editor", |f| f.name.as_str()),
                    false,
                    p,
                )
                .on_press(|st: &mut State| {
                    if st.file.is_some() {
                        st.place = Place::Editor;
                    }
                }),
                // The artboard's `+`. It makes a file, which is the only thing
                // a new tab could be.
                row()
                    .key("t-new")
                    .center()
                    .size(24.0, 24.0)
                    .child(rune::icon(&ui::icon::ADD, 16.0).color(c(p.text_faint)))
                    .on_press(|st: &mut State| st.new_file()),
            ],
        ))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .child(side(s, person, workspace, p))
                // The artboard gives the rail a 1px right border; Rune has no
                // per-side border, so the edge is drawn here.
                .child(el().key("rail-edge").w(1.0).h_full().fill(c(p.line)))
                .child(content),
        );

    // The naming modal, over everything, in D-14's shape.
    match s.prompt.as_ref() {
        Some(prompt) if !prompt.live() => modal(s, prompt, p),
        _ => screen,
    }
}

// --- destinations reached from the rail ---------------------------------

/// **D-61** — the account, drawn from `/me` rather than from a fixture.
fn settings(s: &State, p: Palette) -> El {
    let field = |key: &'static str, label: &'static str, value: String| {
        col()
            .key(key)
            .w_full()
            .gap(space::S2)
            .child(
                text(label.to_owned())
                    .font(label_style())
                    .color(c(p.text_faint)),
            )
            .child(text(value).font(ui_style()).color(c(p.text)))
    };

    col()
        .key("settings")
        .w(420.0)
        .gap(space::S6)
        .child(field(
            "s-name",
            "NAME",
            s.workspace
                .me
                .name
                .clone()
                .unwrap_or_else(|| "—".to_owned()),
        ))
        .child(field(
            "s-email",
            "EMAIL",
            s.workspace
                .me
                .email
                .clone()
                .unwrap_or_else(|| "—".to_owned()),
        ))
        .child(field(
            "s-workspace",
            "WORKSPACE",
            s.workspace
                .me
                .workspace
                .clone()
                .unwrap_or_else(|| "—".to_owned()),
        ))
        .child(field(
            "s-plan",
            "PLAN",
            s.workspace
                .me
                .plan
                .clone()
                .unwrap_or_else(|| "—".to_owned()),
        ))
        .child(
            row().key("s-actions").gap(space::S4).child(
                button("s-signout", "Sign out", Emphasis::Secondary, p)
                    .on_press(|st: &mut State| st.sign_out()),
            ),
        )
}

/// **D-14** — members and seats, reached from the rail's invite card.
///
/// It lists who is really in the workspace. Inviting somebody is `apps/auth`'s
/// and is not built yet, so the field says so rather than offering a box that
/// swallows an address — D-088's rule about controls that do nothing.
fn invite(s: &State, p: Palette) -> El {
    let mut panel = col()
        .key("invite-sheet")
        .w(420.0)
        .gap(space::S5)
        .padding(space::S7)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(
            text(format!(
                "Members of {}",
                s.workspace.me.workspace.clone().unwrap_or_default()
            ))
            .font(title_style())
            .color(c(p.text)),
        );

    for (i, member) in s.members.iter().enumerate() {
        panel = panel.child(
            row()
                .key(format!("m{i}"))
                .w_full()
                .h(40.0)
                .center_y()
                .gap(space::S4)
                .child(
                    row()
                        .key("av")
                        .center()
                        .size(26.0, 26.0)
                        .radius(radius::PILL)
                        .fill(c(p.accent))
                        .child(
                            text(dashboard::initials(&member.name))
                                .font(label_style())
                                .color(c(p.on_accent)),
                        ),
                )
                .child(
                    text(member.name.clone())
                        .font(body_style())
                        .color(c(p.text))
                        .grow(1.0),
                )
                .child(
                    text(crate::rail::role_word(&member.role))
                        .font(body_style())
                        .color(c(p.text_faint)),
                ),
        );
    }

    panel
        .child(
            text(format!(
                "{} of 5 seats \u{00b7} {}",
                s.members.len().max(1),
                s.workspace
                    .me
                    .plan
                    .clone()
                    .unwrap_or_else(|| "Free".to_owned()),
            ))
            .font(label_style())
            .color(c(p.text_faint)),
        )
        .child(
            button("inv-back", "Back to files", Emphasis::Secondary, p)
                .on_press(|st: &mut State| st.place = Place::Dashboard),
        )
}

// --- the content column -------------------------------------------------

/// The title row, the view toggle, and the one thing that makes something.
fn heading(s: &State, p: Palette) -> El {
    let title = match (s.place, s.shelf, s.found.as_ref()) {
        // A destination names itself. The heading saying `Recents` over the
        // members list was the screen contradicting its own content.
        (Place::Settings, _, _) => "Account".to_owned(),
        (Place::Invite, _, _) => "Members".to_owned(),
        (_, Shelf::Archive, _) => "Archive".to_owned(),
        (_, _, Some((term, _))) => format!("Results for “{term}”"),
        _ => s
            .project
            .as_ref()
            .and_then(|id| s.workspace.projects.iter().find(|pr| &pr.id == id))
            .map_or_else(|| "Recents".to_owned(), |pr| pr.name.clone()),
    };

    let mut heading = row()
        .key("hdr")
        .w_full()
        .h(28.0)
        .center_y()
        .gap(space::S5)
        .child(text(title).font(title_style()).color(c(p.text)).grow(1.0))
        // **No status line here.** The artboard's header is title, view toggle
        // and `New file`, and `doc.status_label` is about the *document's*
        // socket — the editor's concern, not a list of files. Only trouble
        // appears, because an error the person cannot see is an error they
        // cannot act on.
        .child(trouble(s, p))
        .child(view_toggle(s, p));

    // Nothing is created from inside the trash.
    if s.shelf == Shelf::Files {
        heading = heading.child(
            button("new", "New file", Emphasis::Primary, p)
                .on_press(|st: &mut State| st.new_file()),
        );
    }
    heading
}

/// **D-07** — two cells, the active one raised.
fn view_toggle(s: &State, p: Palette) -> El {
    let cell = |key: &'static str, icon: &'static rune::Icon, on: bool| {
        row()
            .key(key)
            .center()
            .size(24.0, 22.0)
            .radius(3.0)
            .fill(if on { c(p.raised) } else { ui::clear() })
            .child(rune::icon(icon, 13.0).color(c(if on { p.text } else { p.text_faint })))
    };
    row()
        .key("view")
        .center_y()
        .gap(space::S1)
        .padding(space::S1)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .child(cell("v-grid", &ui::icon::GRID, !s.list).on_press(|st: &mut State| st.list = false))
        .child(cell("v-list", &ui::icon::LIST, s.list).on_press(|st: &mut State| st.list = true))
}

/// What went wrong, or what is in flight. Nothing when neither.
fn trouble(s: &State, p: Palette) -> El {
    let (label, tone) = match (&s.trouble, s.busy) {
        (_, true) => ("Working\u{2026}".to_owned(), p.text_faint),
        (Some(message), false) => (message.clone(), p.reject),
        // The artboard has nothing here, so neither do we.
        (None, false) => (String::new(), p.text_faint),
    };
    text(label).font(label_style()).color(c(tone))
}

/// **D-06b** — what can be done to the selected file.
fn selection_bar(s: &State, file: &api::FileRow, p: Palette) -> El {
    let rename = file.id.clone();
    let delete = file.id.clone();
    let mut bar = row()
        .key("selbar")
        .w_full()
        .h(40.0)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line_strong))
        .child(rune::icon(&ui::icon::FRAME, 14.0).color(c(p.text_dim)))
        .child(text(file.name.clone()).font(ui_style()).color(c(p.text)))
        .child(
            text(format!("in {}", project_of(s, file)))
                .font(label_style())
                .color(c(p.text_faint))
                .grow(1.0),
        );

    if s.shelf == Shelf::Archive {
        let restore = file.id.clone();
        return bar.child(
            button("restore", "Restore", Emphasis::Secondary, p)
                .on_press(move |st: &mut State| st.restore_file(restore.clone())),
        );
    }

    bar = bar.child(
        button("rename", "Rename", Emphasis::Secondary, p)
            .on_press(move |st: &mut State| st.ask(Prompt::RenameFile(rename.clone()))),
    );
    // "Move to…" is one button per destination rather than a picker: a picker
    // needs the popover this screen does not have, and a file lives in one of
    // a handful of projects.
    for project in &s.workspace.projects {
        if file.project.as_deref() == Some(project.id.as_str()) {
            continue;
        }
        let to = project.id.clone();
        let moved = file.id.clone();
        bar = bar.child(
            button(
                &format!("mv-{}", project.id),
                &format!("Move to {}", project.name),
                Emphasis::Secondary,
                p,
            )
            .on_press(move |st: &mut State| st.move_file(moved.clone(), Some(to.clone()))),
        );
    }
    if file.project.is_some() {
        let moved = file.id.clone();
        bar = bar.child(
            button("mv-none", "Move out", Emphasis::Secondary, p)
                .on_press(move |st: &mut State| st.move_file(moved.clone(), None)),
        );
    }
    bar.child(
        button("delete", "Delete", Emphasis::Danger, p)
            .on_press(move |st: &mut State| st.delete_file(delete.clone())),
    )
}

/// **D-12** — the retention banner above the trash.
fn retention(p: Palette) -> El {
    row()
        .key("retention")
        .w_full()
        .h(44.0)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(rune::icon(&ui::icon::WARNING, 14.0).color(c(p.text_faint)))
        .child(
            text("Deleted files stay here until you restore them.".to_owned())
                .font(body_style())
                .color(c(p.text_dim))
                .grow(1.0),
        )
}

/// The files, as cards that open.
fn grid(s: &State, files: &[&api::FileRow], p: Palette) -> El {
    let mut grid = row().key("grid").w_full().gap(space::S6).flex_wrap();
    for (i, file) in files.iter().enumerate() {
        let id = file.id.clone();
        let chosen = s.selection.as_deref() == Some(file.id.as_str());
        // **Selection is chrome, and goes on the card — never in the thumbnail.**
        // `card`'s fourth argument tints a block *inside* the artwork plate; it
        // is there to vary the fixtures, and using it for selection drew the
        // app's state into the user's drawing, which is the one place it must
        // never appear (`0013-design-conventions.md`).
        let mut cell = dashboard::card(format!("f{i}"), &file.name, &project_of(s, file), false, p);
        if chosen {
            cell = cell.border(1.0, c(p.accent));
        }
        grid = grid.child(cell.on_press(move |st: &mut State| st.choose(&id)));
    }
    grid
}

/// **D-07** — the same files as a table, ported from the artboard.
///
/// Four lanes at the widths the design gives them: `Name` 420, `Edited` 180,
/// `Shared with` filling, and a 14px trailing cell for the row menu. Rows are
/// 44 high with a `line` rule under each and a `line-strong` rule under the
/// head. Those numbers are the artboard's, read with `get_jsx`.
fn table(s: &State, files: &[&api::FileRow], p: Palette) -> El {
    let head = row()
        .key("th")
        .w_full()
        .h(34.0)
        .center_y()
        .gap(space::S6)
        .px(space::S6)
        .child(
            text("Name".to_owned())
                .font(label_style())
                .color(c(p.text_faint))
                .w(NAME_LANE),
        )
        // `Edited` is the sorted column, which is why it is the lit one and
        // the only one carrying a chevron.
        .child(
            row()
                .key("h-edited")
                .center_y()
                .gap(5.0)
                .w(EDITED_LANE)
                .child(
                    text("Edited".to_owned())
                        .font(label_style())
                        .color(c(p.text)),
                )
                .child(rune::icon(&ui::icon::CHEVRON, 9.0).color(c(p.text))),
        )
        .child(
            text("Shared with".to_owned())
                .font(label_style())
                .color(c(p.text_faint))
                .grow(1.0),
        )
        .child(el().key("h-menu").w(14.0));

    let mut rows = col()
        .key("rows")
        .w_full()
        .child(head)
        .child(el().key("head-rule").w_full().h(1.0).fill(c(p.line_strong)));

    for (i, file) in files.iter().enumerate() {
        let id = file.id.clone();
        let chosen = s.selection.as_deref() == Some(file.id.as_str());
        let open = (*file).clone();
        rows = rows
            .child(
                row()
                    .key(format!("r{i}"))
                    .w_full()
                    .h(44.0)
                    .center_y()
                    .gap(space::S6)
                    .px(space::S6)
                    .fill(if chosen { c(p.raised) } else { ui::clear() })
                    .child(
                        row()
                            .key("n")
                            .center_y()
                            .gap(10.0)
                            .w(NAME_LANE)
                            .child(rune::icon(&ui::icon::FRAME, 14.0).color(c(p.text_dim)))
                            .child(text(file.name.clone()).font(ui_style()).color(c(p.text))),
                    )
                    .child(
                        text(edited(file.updated_at, s.now))
                            .font(body_style())
                            .color(c(p.text_faint))
                            .w(EDITED_LANE),
                    )
                    // `Shared with` is a lane the artboard fills with avatars.
                    // The API returns no member list, so it stays empty rather
                    // than inventing collaborators — and the lane stays, or
                    // every row below would shift left of the head.
                    .child(row().key("shared").grow(1.0))
                    .child(
                        row()
                            .key("more")
                            .center()
                            .size(14.0, 14.0)
                            .child(rune::icon(&ui::icon::MORE, 14.0).color(c(p.text_faint)))
                            .on_press(move |st: &mut State| st.choose(&id)),
                    )
                    .on_press(move |st: &mut State| st.activate(&open)),
            )
            .child(el().key(format!("rule{i}")).w_full().h(1.0).fill(c(p.line)));
    }
    rows
}

/// The `Name` lane, from the artboard.
const NAME_LANE: f32 = 420.0;
/// The `Edited` lane, likewise.
const EDITED_LANE: f32 = 180.0;

/// `2 hours ago`, from two Unix timestamps.
///
/// Written here rather than taken from a crate because `apps/desktop` carries
/// no date dependency and this is the only place that needs one. It rounds
/// down and stops at weeks: a design file edited four months ago does not need
/// to know it was seventeen weeks.
fn edited(updated_at: u64, now: u64) -> String {
    if updated_at == 0 {
        // A server too old to send a time. `—` rather than a guess.
        return "\u{2014}".to_owned();
    }
    let seconds = now.saturating_sub(updated_at);
    let plural = |n: u64, unit: &str| {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    };
    match seconds {
        0..=59 => "just now".to_owned(),
        60..=3_599 => plural(seconds / 60, "minute"),
        3_600..=86_399 => plural(seconds / 3_600, "hour"),
        86_400..=172_799 => "yesterday".to_owned(),
        172_800..=604_799 => plural(seconds / 86_400, "day"),
        _ => plural(seconds / 604_800, "week"),
    }
}

/// **D-13**, and it says *which* nothing.
///
/// An empty project, an empty trash and a search that found nothing are three
/// situations, and one message for all three explains none of them.
fn empty(s: &State, p: Palette) -> El {
    let (title, body) = match (s.shelf, s.found.as_ref()) {
        (Shelf::Archive, _) => (
            "Nothing in the archive",
            "Files you delete land here, and can be restored.",
        ),
        (_, Some(_)) => (
            "No files match",
            "Try part of a name. Search looks across the whole workspace.",
        ),
        _ => (
            "Nothing here yet",
            "Start a new file. Everything in it is saved as JSX.",
        ),
    };

    let mut panel = col()
        .key("empty")
        .w_full()
        .grow(1.0)
        .center()
        .gap(space::S5)
        .child(
            row()
                .key("ic")
                .center()
                .size(56.0, 56.0)
                .radius(radius::PANEL)
                .fill(c(p.well))
                .child(rune::icon(&ui::icon::FRAME, 26.0).color(c(p.text_faint))),
        )
        .child(text(title.to_owned()).font(title_style()).color(c(p.text)))
        .child(
            text(body.to_owned())
                .font(body_style())
                .color(c(p.text_faint)),
        );

    if s.shelf == Shelf::Files && s.found.is_none() {
        panel = panel.child(
            button("new2", "New file", Emphasis::Primary, p)
                .on_press(|st: &mut State| st.new_file()),
        );
    }
    panel
}

/// Naming something, in **D-14**'s modal shape.
///
/// Over a dimmed canvas rather than beside the thing being named: a rename
/// field in the rail would be 150px wide, and a workspace name typed into a
/// sidebar reads as a filter.
fn modal(s: &State, prompt: &Prompt, p: Palette) -> El {
    let panel = col()
        .key("modal")
        .w(420.0)
        .gap(space::S5)
        .padding(space::S7)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(
            text(prompt.label().to_owned())
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            row()
                .key("entry")
                .w_full()
                .gap(space::S3)
                .center_y()
                .child(
                    field("name", &s.typed, prompt.placeholder(), true, p)
                        .w(260.0)
                        .grow(1.0),
                )
                .child(
                    button("ok", prompt.verb(), Emphasis::Primary, p)
                        .on_press(|st: &mut State| st.commit()),
                ),
        )
        .child(
            row()
                .key("ft")
                .w_full()
                .center_y()
                .child(
                    text("Return to confirm · Esc to cancel".to_owned())
                        .font(label_style())
                        .color(c(p.text_faint))
                        .grow(1.0),
                )
                .child(
                    button("cancel", "Cancel", Emphasis::Ghost, p)
                        .on_press(|st: &mut State| st.dismiss()),
                ),
        );

    col()
        .key("modal-scrim")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .center()
        .child(panel)
}

// --- what is on screen ---------------------------------------------------

/// The name of the project a file is in, for its meta line.
fn project_of(s: &State, file: &api::FileRow) -> String {
    file.project
        .as_ref()
        .and_then(|id| s.workspace.projects.iter().find(|pr| &pr.id == id))
        .map_or_else(|| "No project".to_owned(), |pr| pr.name.clone())
}

/// The selected file, if it is still in the list being shown.
///
/// Looked up rather than stored whole, so a rename or a move cannot leave the
/// bar describing a file as it was two requests ago.
fn selected(s: &State) -> Option<&api::FileRow> {
    let id = s.selection.as_deref()?;
    visible(s).into_iter().find(|f| f.id == id)
}

/// What the dashboard is showing: the trash, a search, or the files.
///
/// One function, because three call sites deciding this separately is how a
/// heading comes to disagree with the grid under it.
pub(crate) fn visible(s: &State) -> Vec<&api::FileRow> {
    if s.shelf == Shelf::Archive {
        return s.archive.iter().collect();
    }
    if let Some((_, found)) = s.found.as_ref() {
        return found.iter().collect();
    }
    s.workspace
        .files
        .iter()
        .filter(|f| match &s.project {
            Some(id) => f.project.as_deref() == Some(id.as_str()),
            None => true,
        })
        .collect()
}

/// Move between the editor and the dashboard.
pub(crate) fn toggle(s: &mut State) {
    s.place = match s.place {
        Place::Editor => Place::Dashboard,
        // Settings and the invite sheet are destinations *inside* the
        // dashboard, so the way out of them is back to it, not to the editor.
        Place::Dashboard | Place::Settings | Place::Invite => Place::Editor,
    };
}
