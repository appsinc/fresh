//! **D-06**, drawn from the workspace rather than from a fixture.
//!
//! The gallery's dashboard is a picture of this screen; this is the screen. It
//! draws what `GET /me`, `GET /folders` and `GET /files` returned, and pressing
//! a card opens that document (D-086).
//!
//! It is a *destination*, not the gate: sign-in lands in the editor, and `D`
//! comes here. A design tool whose first screen is file management has asked
//! for admin before showing anything.
//!
//! # What it does not draw
//!
//! No "Edited 2 hours ago". The API does not return a timestamp yet, and a
//! card that invents one is a card that looks finished and lies — so the meta
//! line says which project the file is in, which is a fact we have. Rename,
//! move, delete, archive, search and the grid/list toggle are backlogged with
//! the rest of file management.

use rune::{El, col, row, text};
use ui::c;
use ui::chrome::{tab, tab_bar};
use ui::control::{Emphasis, body_style, button, label_style, title_style, tree_row};
use ui::tokens::{Palette, radius, space};

use crate::api;
use crate::screens::dashboard;
use crate::{Place, State};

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
        .unwrap_or_else(|| "Your workspace".to_owned())
        .to_uppercase();

    let files = visible(s);
    let content = col()
        .key("content")
        .grow(1.0)
        .child(heading(s, p))
        .child(if files.is_empty() {
            empty(p)
        } else {
            grid(s, &files, p)
        });

    col()
        .key("home")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        // One tab, and it says where you are. The tab *bar* is the editor's
        // way back (D-086): the file you were in is still open behind this.
        .child(tab_bar(
            p,
            vec![
                tab("t-home", "Dashboard", true, p),
                tab(
                    "t-file",
                    s.file.as_ref().map_or("Editor", |f| f.name.as_str()),
                    false,
                    p,
                ),
            ],
        ))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .child(rail(s, &person, &workspace, p))
                .child(content),
        )
}

/// The rail: the person, the workspace, and its projects.
///
/// The projects are real rows that filter the grid. A label that only looks
/// like a control is worse than no label — this is the smallest thing that
/// makes `project` a noun the person can act on rather than one we claim.
fn rail(s: &State, person: &str, workspace: &str, p: Palette) -> El {
    let mut nav = col().key("projects").w_full().px(space::S3).gap(1.0).child(
        tree_row("all", "All files", 0, s.project.is_none(), p)
            .on_press(|st: &mut State| st.project = None),
    );
    for project in &s.workspace.projects {
        let id = project.id.clone();
        let active = s.project.as_deref() == Some(project.id.as_str());
        nav = nav.child(
            tree_row(&project.id, &project.name, 0, active, p)
                .on_press(move |st: &mut State| st.project = Some(id.clone())),
        );
    }

    dashboard::rail_for(p, person, workspace, nav)
}

/// The title row, and the one thing on this screen that creates something.
fn heading(s: &State, p: Palette) -> El {
    let title = s
        .project
        .as_ref()
        .and_then(|id| s.workspace.projects.iter().find(|pr| &pr.id == id))
        .map_or_else(|| "All files".to_owned(), |pr| pr.name.clone());

    row()
        .key("hdr")
        .w_full()
        .h(56.0)
        .center_y()
        .gap(space::S5)
        .px(space::S8)
        .child(text(title).font(title_style()).color(c(p.text)))
        .child(row().key("sp").grow(1.0))
        .child(status(s, p))
        .child(
            button("new", "New file", Emphasis::Primary, p)
                .on_press(|st: &mut State| st.new_file()),
        )
}

/// What the link is doing, in the one place a person looks for it.
fn status(s: &State, p: Palette) -> El {
    let label = s
        .trouble
        .clone()
        .unwrap_or_else(|| s.doc.status_label().to_owned());
    text(label).font(label_style()).color(c(p.text_faint))
}

/// The files, as cards that open.
fn grid(s: &State, files: &[&api::FileRow], p: Palette) -> El {
    // **Full width, not the gallery's 620.** That cap exists in the fixture
    // screens so `flex_wrap` has something to wrap against inside an artboard;
    // here the content column is the bound, and capping it would leave two
    // thirds of a 1440-wide window empty.
    let mut grid = row()
        .key("grid")
        .w_full()
        .gap(space::S6)
        .flex_wrap()
        .padding(space::S8);

    for (i, file) in files.iter().enumerate() {
        let open = (*file).clone();
        let project = file
            .project
            .as_ref()
            .and_then(|id| s.workspace.projects.iter().find(|pr| &pr.id == id))
            .map_or_else(|| "No project".to_owned(), |pr| pr.name.clone());
        // The open file reads as selected, which is what the accent means
        // everywhere else in this app.
        let current = s.file.as_ref().is_some_and(|f| f.id == file.id);
        grid = grid.child(
            dashboard::card(format!("f{i}"), &file.name, &project, current, p)
                .on_press(move |st: &mut State| st.open(open.clone())),
        );
    }
    grid
}

/// D-13, for a project with nothing in it yet.
fn empty(p: Palette) -> El {
    col()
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
        .child(
            text("Nothing here yet")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            text("Start a new file. Everything in it is saved as JSX.")
                .font(body_style())
                .color(c(p.text_faint)),
        )
        .child(
            button("new2", "New file", Emphasis::Primary, p)
                .on_press(|st: &mut State| st.new_file()),
        )
}

/// The files the chosen project contains, or all of them.
pub(crate) fn visible(s: &State) -> Vec<&api::FileRow> {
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
        Place::Dashboard => Place::Editor,
    };
}
