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
use ui::chrome::{TabKind, tab, window_tab_bar};
use ui::control::{
    Emphasis, body_style, button, button_icon, field_shell, label_style, page_style, title_style,
};
use ui::tokens::{Palette, radius, space};

use crate::listing;
use crate::manage::{Prompt, Shelf, Sort};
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
    // **The heading stays, the list moves.** A scroll viewport around the
    // whole column would take the title and the `New file` button with it,
    // and a file browser whose actions scroll away is a file browser you
    // have to scroll back up to use.
    // **The viewport and its content are two elements.** Every scroll view in
    // Rune's own suite is a sized box around exactly one child, and ours was
    // the box itself with four children hung off it: the gesture arrived, the
    // frame advanced, and nothing moved. Here `content` is the stack that
    // grows and `scroller` below is the window onto it.
    let mut content = col().key("stack").w_full().gap(space::S5);

    // **Right-click on the space the files sit on.** On the column rather
    // than on a backdrop element: a row's own handler runs first and stops
    // here, so clicking a file opens the file's menu and clicking past the
    // last one opens this. Only where something can be made — the trash
    // offers nothing to create.
    if s.shelf != Shelf::Archive && s.place == Place::Dashboard {
        content = content.on_secondary_press(|st: &mut State, at, _| {
            st.open_context(crate::manage::Menu::Background(crate::menus::at(
                at.x, at.y,
            )));
        });
    }

    // **Settings replaces the list and keeps the rail**, and it is reached
    // from two places that used to be different screens: the account menu,
    // and the rail's invite card — which now opens the Team section rather
    // than a sheet of its own. One place to manage a workspace beats two
    // that drift.
    //
    // Not inside the content stack: Settings is two columns with its own
    // scrolling, and putting it in the list's viewport would scroll the
    // section nav away with the section.
    if matches!(s.place, Place::Settings | Place::Invite) {
        let page = col()
            .key("content")
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .padding(space::S8)
            .child(crate::settings::view(s, p));
        return shell(s, &person, &workspace, page, p);
    }

    if s.shelf == Shelf::Archive {
        content = content.child(retention(p));
    }
    // **The projects, where Paper puts them.** Only in *Files*: inside one
    // project there is nothing to navigate to, and the trash has no projects.
    if s.shelf == Shelf::Files
        && s.project.is_none()
        && s.found.is_none()
        && !s.workspace.projects.is_empty()
    {
        content = content.child(folders(s, p));
    }

    content = content.child(if files.is_empty() {
        listing::empty(s, p)
    } else if s.list {
        listing::table(s, &files, p)
    } else {
        listing::grid(s, &files, p)
    });

    let page = col()
        .key("content")
        .grow(1.0)
        .min_w(0.0)
        // **Without this the list does not scroll, it overflows.** A flex
        // child is sized to its content unless it is told it may be smaller,
        // so a long file list made this column taller than the window — and
        // the rail beside it, being `h_full` of that column, took its own
        // foot off the bottom of the screen with it.
        .min_h(0.0)
        .padding(space::S8)
        .gap(space::S5)
        .child(heading(s, p))
        .child(scroller(content));

    shell(s, &person, &workspace, page, p)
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
                // **It has a handler because it needs one.** From Settings or
                // the members sheet this tab is the way back to the files,
                // and without one it was a control that did nothing from the
                // two places you most want to press it (D-088).
                tab(
                    "t-home",
                    "Dashboard",
                    TabKind::Dashboard,
                    s.place == Place::Dashboard,
                    p,
                )
                .on_press(|st: &mut State| {
                    st.place = Place::Dashboard;
                    st.menu = None;
                }),
                tab(
                    "t-file",
                    s.file.as_ref().map_or("Editor", |f| f.name.as_str()),
                    TabKind::File,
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
                .min_h(0.0)
                .child(side(s, person, workspace, p))
                // The artboard gives the rail a 1px right border; Rune has no
                // per-side border, so the edge is drawn here.
                .child(el().key("rail-edge").w(1.0).h_full().fill(c(p.line)))
                .child(content),
        );

    // **The menu goes on the screen root, not in the rail.** `El::anchored`
    // only escapes its clipping ancestors from here, and the whole point of
    // the popovers is that they float over the content instead of shoving the
    // rail's rows down (`menus`).
    let screen = match crate::menus::open(s, p) {
        Some(overlay) => screen.child(overlay),
        None => screen,
    };

    // **The naming modal goes over the screen, not instead of it.** It used
    // to replace it, which an opaque scrim hid; the moment the scrim became
    // translucent it was obvious, because there was nothing behind it to see.
    // Pinned to all four edges so it covers the window wherever it sits in
    // the tree.
    // **Over everything, including the naming modal.** `⌘/` is meant to
    // answer "what was that key" at any moment, and a reference that the
    // dialog in front of it can hide is a reference you cannot consult.
    let screen = match crate::settings::shortcuts::view(s, p) {
        Some(overlay) => screen.child(overlay.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))),
        None => screen,
    };

    let screen = match crate::screens::import_dialog::overlay(s, p) {
        Some(overlay) => screen.child(overlay.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))),
        None => screen,
    };

    let screen = match crate::screens::import_dialog::report_overlay(s, p) {
        Some(overlay) => screen.child(overlay.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))),
        None => screen,
    };

    let screen = match crate::onboarding::overlay_live(s, p) {
        Some(overlay) => screen.child(overlay.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))),
        None => screen,
    };

    match s.prompt.as_ref() {
        Some(prompt) if !prompt.live() => {
            screen.child(modal(s, prompt, p).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
        }
        _ => screen,
    }
}

// --- the content column -------------------------------------------------

/// The breadcrumb, the view toggle, and the two things that make something.
fn heading(s: &State, p: Palette) -> El {
    let mut heading = row()
        .key("hdr")
        .w_full()
        .h(40.0)
        .center_y()
        .gap(space::S5)
        .child(crumbs(s, p))
        // **No status line here.** `doc.status_label` is about the
        // *document's* socket — the editor's concern, not a list of files.
        // Only trouble appears, because an error the person cannot see is an
        // error they cannot act on.
        .child(trouble(s, p))
        .child(view_toggle(s, p));

    // Nothing is created from inside the trash.
    if s.shelf != Shelf::Archive {
        heading = heading
            .child(
                button("import", "Import", Emphasis::Secondary, p)
                    .on_press(|st: &mut State| st.open_import()),
            )
            .child(
                button_icon(
                    "new-folder",
                    "New folder",
                    &ui::icon::ADD,
                    Emphasis::Secondary,
                    p,
                )
                .on_press(|st: &mut State| st.ask(Prompt::NewProject)),
            )
            .child(
                button_icon("new", "New file", &ui::icon::ADD, Emphasis::Primary, p)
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

/// Where you are, as a path you can click your way back along.
///
/// **One crumb most of the time.** Only a project has a parent worth naming,
/// and a breadcrumb that is always `Files / …` on a screen with no hierarchy
/// is furniture. The trail appears when there is a trail.
fn crumbs(s: &State, p: Palette) -> El {
    let here = match (s.place, s.shelf, s.found.as_ref()) {
        (Place::Settings, _, _) => "Account".to_owned(),
        (Place::Invite, _, _) => "Members".to_owned(),
        (_, Shelf::Archive, _) => "Archive".to_owned(),
        (Place::Dashboard, Shelf::Recents, None) => "Recents".to_owned(),
        (_, _, Some((term, _))) => format!("Results for “{term}”"),
        _ => s
            .project
            .as_ref()
            .and_then(|id| s.workspace.projects.iter().find(|pr| &pr.id == id))
            .map_or_else(|| "Files".to_owned(), |pr| pr.name.clone()),
    };

    let mut trail = row().key("crumbs").center_y().gap(space::S4).grow(1.0);

    // A project sits inside *Files*, and that is the only parent we have.
    if s.place == Place::Dashboard && s.shelf == Shelf::Files && s.project.is_some() {
        trail = trail
            .child(
                text("Files".to_owned())
                    .font(page_style())
                    .color(c(p.text_faint))
                    .on_press(|st: &mut State| {
                        st.project = None;
                        st.found = None;
                        st.selection = None;
                    }),
            )
            .child(
                text("/".to_owned())
                    .font(page_style())
                    .color(c(p.line_strong)),
            );
    }

    trail.child(text(here).font(page_style()).color(c(p.text)))
}

/// The window onto the content stack.
///
/// Separate from the stack it holds because a Rune scroll viewport is a box
/// around one child — see the note where the stack is built.
fn scroller(stack: El) -> El {
    col()
        .key("list")
        .w_full()
        .grow(1.0)
        // Both are needed: `grow` gives the viewport the leftover height,
        // `min_h` lets it be shorter than what it contains. Without the
        // second it is sized to its content and there is nothing to scroll.
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(stack)
}

/// The projects, as cards above the files.
///
/// Clicking one filters the grid to it, which is what the rail rows used to
/// do — the navigation did not change, only where it lives.
fn folders(s: &State, p: Palette) -> El {
    let mut grid = row().key("folders").w_full().gap(space::S5).flex_wrap();
    for project in &s.workspace.projects {
        let id = project.id.clone();
        let menu_id = project.id.clone();
        grid = grid.child(
            dashboard::folder_card(format!("d-{}", project.id), &project.name, p)
                .on_press(move |st: &mut State| {
                    st.project = Some(id.clone());
                    st.shelf = Shelf::Files;
                    st.found = None;
                    st.selection = None;
                })
                .on_secondary_press(move |st: &mut State, at, _| {
                    st.open_context(crate::manage::Menu::Project(
                        menu_id.clone(),
                        crate::menus::at(at.x, at.y),
                    ));
                }),
        );
    }
    grid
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

/// Naming something, in **D-14**'s modal shape.
///
/// Over a dimmed canvas rather than beside the thing being named: a rename
/// field in the rail would be 150px wide, and a workspace name typed into a
/// sidebar reads as a filter.
fn modal(s: &State, prompt: &Prompt, p: Palette) -> El {
    let panel = col()
        .key("modal")
        .w(440.0)
        .gap(space::S6)
        .padding(space::S7)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .shadow(24.0, 64.0, c(p.shadow))
        // The panel swallows the press so clicking inside it does not reach
        // the scrim's dismiss below.
        .on_press(|_st: &mut State| {})
        // **A title row, not a title.** A dialog needs a way out that does
        // not depend on knowing a shortcut, and the close is where every
        // other dialog on the platform puts it.
        .child(
            row()
                .key("head")
                .w_full()
                .center_y()
                .gap(space::S4)
                .child(
                    text(prompt.label().to_owned())
                        .font(title_style())
                        .color(c(p.text))
                        .grow(1.0),
                )
                .child(
                    row()
                        .key("x")
                        .role("button")
                        .label("Close")
                        .focusable(true)
                        .center()
                        .size(26.0, 26.0)
                        .radius(radius::CONTROL)
                        .fill(c(p.well))
                        .child(rune::icon(&ui::icon::CLOSE, 14.0).color(c(p.text_dim)))
                        .on_press(|st: &mut State| st.dismiss()),
                ),
        )
        // Full width. It was sharing the row with the primary button, which
        // left the thing you are actually doing the smaller half of it.
        .child(field_shell(
            "name",
            p,
            ui::control::input(&s.prompt_field, prompt.placeholder(), p)
                .on_edit(|st: &mut State| &mut st.prompt_field)
                .on_submit(|st: &mut State, _| st.commit()),
        ))
        // The hint, then the two buttons, in the order every dialog puts
        // them: the one that changes nothing first.
        .child(
            row()
                .key("ft")
                .w_full()
                .center_y()
                .gap(space::S4)
                .child(
                    text("Return to confirm".to_owned())
                        .font(label_style())
                        .color(c(p.text_faint))
                        .grow(1.0),
                )
                .child(
                    button("cancel", "Cancel", Emphasis::Secondary, p)
                        .on_press(|st: &mut State| st.dismiss()),
                )
                .child(
                    button("ok", prompt.verb(), Emphasis::Primary, p)
                        .on_press(|st: &mut State| st.commit()),
                ),
        );

    col()
        .key("modal-scrim")
        // **Translucent.** An opaque scrim hides what the dialog is about —
        // you cannot see the project you are renaming, which is the one piece
        // of context the dialog does not repeat.
        .fill(c(p.shadow))
        .center()
        // Clicking outside closes it: the third way out after the key and the
        // buttons, and the one people try first.
        .on_press(|st: &mut State| st.dismiss())
        .child(panel)
}

// --- what is on screen ---------------------------------------------------

/// What the dashboard is showing: the trash, a search, or the files.
///
/// One function, because three call sites deciding this separately is how a
/// heading comes to disagree with the grid under it.
pub(crate) fn visible(s: &State) -> Vec<&api::FileRow> {
    let mut files: Vec<&api::FileRow> = if s.shelf == Shelf::Archive {
        s.archive.iter().collect()
    } else if let Some((_, found)) = s.found.as_ref() {
        found.iter().collect()
    } else {
        s.workspace
            .files
            .iter()
            .filter(|f| match &s.project {
                Some(id) => f.project.as_deref() == Some(id.as_str()),
                None => true,
            })
            .collect()
    };

    // Recents is what it says (D-06): newest edit first, whatever the sort
    // control on the Files shelf is set to.
    if s.shelf == Shelf::Recents && s.found.is_none() {
        files.sort_by_key(|f| f.updated_at);
        files.reverse();
        return files;
    }

    // Ordered here, so the heading, the grid, the table and the keyboard all
    // walk the same sequence. Arrows moving through a different order than the
    // eye sees is the kind of bug that reads as the app being possessed.
    match s.sort {
        Sort::Edited => files.sort_by_key(|f| f.updated_at),
        // Case-insensitive: `apple` and `Apple` landing in two different places
        // is not an ordering anybody asked for.
        Sort::Name => files.sort_by_key(|f| f.name.to_lowercase()),
    }
    if s.sort_desc {
        files.reverse();
    }
    files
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
