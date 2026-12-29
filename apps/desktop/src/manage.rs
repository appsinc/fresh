//! What the dashboard *does* — D-088, the half of D-06 that is not drawing.
//!
//! Every control on that screen ends in one of these: rename, move, delete,
//! restore, search, a new project, a new workspace, or switching to one. They
//! are collected here rather than in `session.rs` because that file is about
//! the landing and this one is about a person clicking things, and together
//! they would be past the line cap by the end of the week.
//!
//! # One channel, not one per action
//!
//! Each of these is a blocking HTTP call on a worker thread, and the shell
//! learns the answer by polling. The landing has its own receiver because it
//! arrives once per sign-in; everything here shares a single [`Task`] channel.
//! Thirteen receivers on `State` would be thirteen `try_recv` arms in `poll`
//! that differ only in which field they clear.
//!
//! # Optimism, and why there is none
//!
//! Nothing here edits the local list and then confirms. A dashboard that shows
//! a renamed file before the server has agreed is a dashboard that has to be
//! able to take it back, and the honest version of taking it back is a second
//! redraw saying something different — which is worse than a redraw that waits.
//! These calls are a round trip to a Worker next to its database; the screen
//! says what it is doing and then says what happened.

use crate::optimistic::Change;
use crate::{State, api, auth, spawn, team};

/// What a dashboard action came back with.
///
/// `Done` carries no payload because most of these are followed by a refresh:
/// the server is the list, and re-reading it is cheaper to be right about than
/// patching a local copy.
pub(crate) enum Task {
    /// The trash.
    Archive(Vec<api::FileRow>),
    /// Files matching the search, and the term they matched.
    Found(String, Vec<api::FileRow>),
    /// The workspaces this person belongs to.
    Memberships(Vec<auth::Membership>),
    /// Who else is in the current workspace.
    Members(Vec<team::Member>),
    /// A new token, for a workspace that is now the active one.
    Switched(Box<auth::Session>),
    /// Invitations waiting to be accepted, and what this caller may do.
    ///
    /// The flag is whether the *last* invitation's email actually went. It
    /// rides with the list rather than being its own task because the list
    /// has to refresh either way: an invitation that exists but is reported
    /// as a failure is the bug this replaced, where the row only appeared
    /// after navigating away and back.
    Invitations(Vec<team::Invitation>, team::TeamPermission, bool),
    /// The plan, the seats and the price.
    Billing(Box<team::Billing>),
    /// A Stripe-hosted page to open in the browser.
    ///
    /// Carried back rather than opened on the worker thread so that opening
    /// a browser is something the UI thread does, once, with the rest of the
    /// state settled — and so a failed call opens nothing at all.
    BillingLink(String),
}

/// Where a menu opens.
///
/// **Two cases, because there are two.** A right-click happens at a point and
/// the menu belongs under the cursor; a button press happens *to a control*
/// and the menu belongs beside it — `on_press` is given no position, and
/// inventing one would put the menu somewhere the pointer is not.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum At {
    /// The window point a right-click happened at.
    Point([f32; 4]),
    /// The key of the control that opened it.
    Beside(String),
}

/// Which overlay is open, and what it is about.
///
/// **One field rather than a flag per menu.** Two menus open at once is a bug
/// a person sees immediately, and with a flag each it is a bug every new
/// handler has to remember not to write. Here it cannot be expressed.
///
/// The context menus carry the window point they were opened at, because
/// `El::anchored_rect` positions a menu at a rect and a right-click gives a
/// point — a menu that opened anywhere but under the cursor would feel broken
/// however correct its contents.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Menu {
    /// The workspace switcher, under the rail's top row.
    Workspace,
    /// The account menu, above the rail's bottom row.
    Account,
    /// A file's menu, at the point it was opened.
    File(String, At),
    /// A project's menu.
    Project(String, At),
    /// The file area's own menu, where there is no file under the cursor.
    Background(At),
    /// An archived file's menu. Separate from [`Menu::File`] because the only
    /// thing you can do with a deleted file is bring it back.
    Archived(String, At),
}

/// What is being typed, and what will happen when it is.
///
/// A text prompt rather than an inline edit: the shell routes keys to one
/// place at a time, and the thing a person is typing into has to be
/// unambiguous when the answer is "whatever had focus".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Prompt {
    /// Filter the workspace by name (D-10).
    Search,
    /// Name a new project.
    NewProject,
    /// Rename the project with this id.
    RenameProject(String),
    /// Rename the file with this id.
    RenameFile(String),
    /// Name a new workspace.
    NewWorkspace,
    /// Rename the selected layer, carrying its current name as the seed.
    RenameLayer(String),
}

impl Prompt {
    /// What the field asks for, above the caret.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Search => "Search files",
            Self::NewProject => "Name the project",
            Self::RenameProject(_) => "Rename project",
            Self::RenameFile(_) => "Rename file",
            Self::NewWorkspace => "Name the workspace",
            Self::RenameLayer(_) => "Rename layer",
        }
    }

    /// What the empty field says.
    pub(crate) fn placeholder(&self) -> &'static str {
        match self {
            Self::Search => "Part of a name",
            Self::NewProject | Self::RenameProject(_) => "Project name",
            Self::RenameFile(_) => "File name",
            Self::NewWorkspace => "Workspace name",
            Self::RenameLayer(_) => "Layer name",
        }
    }

    /// The button that commits it, named for what it does rather than "OK".
    pub(crate) fn verb(&self) -> &'static str {
        match self {
            Self::Search => "Search",
            Self::NewProject => "Create",
            Self::NewWorkspace => "Create",
            Self::RenameProject(_) | Self::RenameFile(_) | Self::RenameLayer(_) => "Rename",
        }
    }

    /// Whether every keystroke should act, rather than only `Enter`.
    ///
    /// Search filters as you type because the result *is* the feedback. A
    /// rename must not: renaming on every keystroke would write `D`, `De`,
    /// `Des` to the server and leave whichever arrived last as the name.
    pub(crate) fn live(&self) -> bool {
        matches!(self, Self::Search)
    }
}

/// Which column the list is ordered by.
///
/// The artboard puts a chevron on `Edited` and lights that header, which is a
/// sort control saying it is the sorted column. It was drawn and dead; this is
/// what makes the claim true.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sort {
    /// Most recently edited first, which is what `Recents` means.
    Edited,
    /// A to Z, for finding a name you already know.
    Name,
}

/// Which list the dashboard is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shelf {
    /// Files that exist (D-06).
    Files,
    /// Files in the trash, with a way back (D-08).
    Archive,
}

impl State {
    /// Run a dashboard action on a worker thread.
    ///
    /// Takes the API client by clone so the closure owns everything it needs;
    /// does nothing when there is no client, which is the signed-out case and
    /// not an error.
    fn task(&mut self, job: impl FnOnce(api::Api) -> Result<Task, api::ApiError> + Send + 'static) {
        let Some(api) = self.api.clone() else {
            return;
        };
        self.busy = true;
        self.trouble = None;
        self.task_rx = Some(spawn(self.waker.clone(), move || job(api)));
    }

    /// The same, for a call that goes to `apps/auth` rather than `apps/api`.
    ///
    /// A separate seam because the token is the only thing the two share: one
    /// owns identity and the other owns documents, and a helper that blurred
    /// them would be the first step towards either reading the other's tables.
    pub(crate) fn auth_task(
        &mut self,
        job: impl FnOnce(String) -> Result<Task, auth::AuthError> + Send + 'static,
    ) {
        let Some(token) = self.api.as_ref().map(|a| a.token().to_owned()) else {
            return;
        };
        self.busy = true;
        self.trouble = None;
        self.task_rx = Some(spawn(self.waker.clone(), move || {
            job(token).map_err(|e| api::ApiError::Refused(e.to_string()))
        }));
    }

    // --- files ---------------------------------------------------------

    pub(crate) fn rename_file(&mut self, id: String, name: String) {
        let (target, new) = (id.clone(), name.clone());
        self.optimistic(Change::RenameFile { id, name }, move |api| {
            api.rename_file(&target, &new).map(|_| ())
        });
    }

    /// Delete a file. **To the trash**, which is why there is no confirmation:
    /// the undo is a visible place you can go and get it back from, and a
    /// dialog guarding a reversible action teaches people to dismiss dialogs.
    pub(crate) fn delete_file(&mut self, id: String) {
        // The open file going to the trash leaves the editor on a document
        // nothing points at any more.
        if self.file.as_ref().is_some_and(|f| f.id == id) {
            self.file = None;
        }
        let target = id.clone();
        self.optimistic(Change::DeleteFile { id }, move |api| {
            api.delete_file(&target).map(|_| ())
        });
    }

    pub(crate) fn restore_file(&mut self, id: String) {
        // The row comes out of the archive we are already showing, so the
        // file is back in the list before the request is sent.
        let Some(row) = self.archive.iter().find(|f| f.id == id).cloned() else {
            return;
        };
        self.archive.retain(|f| f.id != id);
        let target = id.clone();
        self.optimistic(
            Change::RestoreFile {
                id,
                row: Box::new(row),
            },
            move |api| api.restore_file(&target).map(|_| ()),
        );
    }

    /// Move a file into a project, or out of all of them.
    pub(crate) fn move_file(&mut self, id: String, project: Option<String>) {
        let (target, to) = (id.clone(), project.clone());
        self.optimistic(Change::MoveFile { id, project }, move |api| {
            api.move_file(&target, to.as_deref()).map(|_| ())
        });
    }

    pub(crate) fn load_archive(&mut self) {
        self.task(move |api| api.archive().map(Task::Archive));
    }

    pub(crate) fn search(&mut self, term: String) {
        if term.trim().is_empty() {
            self.found = None;
            return;
        }
        self.task(move |api| {
            api.search(&term)
                .map(|files| Task::Found(term.clone(), files))
        });
    }

    // --- projects ------------------------------------------------------

    pub(crate) fn create_project(&mut self, name: String) {
        // Ours, so the project is in the rail now and the server stores the
        // same id (D-093).
        let id = self.fresh_id(ids::Kind::Folder);
        self.create_project_with(id, name);
    }

    /// Make a project whose id is already decided — an agent's
    /// `create_project` (D-094), which was told the id before this ran.
    pub(crate) fn create_project_with(&mut self, id: String, name: String) {
        let (mine, label) = (id.clone(), name.clone());
        self.optimistic(Change::CreateProject { id, name }, move |api| {
            api.create_folder(&mine, &label).map(|_| ())
        });
    }

    pub(crate) fn rename_project(&mut self, id: String, name: String) {
        let (target, new) = (id.clone(), name.clone());
        self.optimistic(Change::RenameProject { id, name }, move |api| {
            api.rename_folder(&target, &new).map(|_| ())
        });
    }

    /// Delete a project. The files in it survive, unfiled.
    pub(crate) fn delete_project(&mut self, id: String) {
        // The filter cannot stay pointed at a project that is gone, or the
        // grid would be permanently empty with no way to tell why.
        if self.project.as_deref() == Some(id.as_str()) {
            self.project = None;
        }
        let target = id.clone();
        self.optimistic(Change::DeleteProject { id }, move |api| {
            api.delete_folder(&target).map(|_| ())
        });
    }

    // --- workspaces ----------------------------------------------------

    /// Who else is in this workspace, for the invite sheet.
    pub(crate) fn load_members(&mut self) {
        let Some(id) = self.workspace.me.workspace_id.clone() else {
            return;
        };
        self.auth_task(move |token| team::members(&token, &id).map(Task::Members));
    }

    pub(crate) fn load_memberships(&mut self) {
        self.auth_task(move |token| auth::workspaces(&token).map(Task::Memberships));
    }

    pub(crate) fn create_workspace(&mut self, name: String) {
        self.auth_task(move |token| {
            // Created and then switched into, because a workspace you are not
            // in is not something a person asked to make.
            let made = auth::create_workspace(&token, &name)?;
            auth::switch_workspace(&token, &made.id).map(|s| Task::Switched(Box::new(s)))
        });
    }

    /// Open this menu, or close it when it is the one already open.
    ///
    /// The toggle is here rather than in each caller so "clicking the open
    /// trigger closes it" cannot be forgotten by one of them.
    pub(crate) fn toggle_menu(&mut self, menu: Menu) {
        // A filter left over from last time would make the switcher open
        // showing a subset of the workspaces with no visible reason why.
        self.workspace_filter.text.clear();
        self.menu = if self.menu.as_ref() == Some(&menu) {
            None
        } else {
            Some(menu)
        };
    }

    /// Open a context menu, and make its subject the selection.
    ///
    /// **Selecting first is the point.** A right-click that left the previous
    /// selection alone would show a menu about one file while the bar below
    /// describes another, and whichever one the next action used would be
    /// wrong half the time.
    pub(crate) fn open_context(&mut self, menu: Menu) {
        match &menu {
            Menu::File(id, _) | Menu::Archived(id, _) => self.selection = Some(id.clone()),
            Menu::Background(_) => self.selection = None,
            Menu::Project(..) | Menu::Workspace | Menu::Account => {}
        }
        self.menu = Some(menu);
    }

    pub(crate) fn switch_workspace(&mut self, id: String) {
        self.menu = None;
        self.auth_task(move |token| {
            auth::switch_workspace(&token, &id).map(|s| Task::Switched(Box::new(s)))
        });
    }

    /// What pressing a row or a card does: open it, or bring it back.
    ///
    /// In the trash a file is not a document to open — the only thing to do
    /// with it is restore it, and a click that opened a deleted file would be
    /// a click into a document that is not there.
    pub(crate) fn activate(&mut self, file: &api::FileRow) {
        if self.shelf == Shelf::Archive {
            self.restore_file(file.id.clone());
        } else {
            self.open(file.clone());
        }
    }

    /// Order by a column, or reverse it when it is already the one.
    ///
    /// Pressing the sorted column again reverses it, which is what every table
    /// in every tool does; pressing the other column switches to it in its own
    /// natural direction — newest first for a time, A to Z for a name.
    pub(crate) fn sort_by(&mut self, column: Sort) {
        if self.sort == column {
            self.sort_desc = !self.sort_desc;
        } else {
            self.sort = column;
            self.sort_desc = matches!(column, Sort::Edited);
        }
    }

    /// Select a file, or clear the selection by choosing it again.
    ///
    /// Selecting is deliberately a *different* gesture from opening: the row
    /// opens, the trailing control selects. A dashboard where the only click
    /// both navigates away and reveals a Delete button is one people press by
    /// accident.
    pub(crate) fn choose(&mut self, id: &str) {
        self.selection = match self.selection.as_deref() {
            Some(open) if open == id => None,
            _ => Some(id.to_owned()),
        };
    }

    // --- the prompt ----------------------------------------------------

    /// Start typing, with whatever the thing is currently called.
    pub(crate) fn ask(&mut self, prompt: Prompt) {
        let opening = match &prompt {
            // Rename opens on the current name, because the common rename is
            // an edit of it rather than a replacement.
            Prompt::RenameFile(id) => self
                .workspace
                .files
                .iter()
                .find(|f| &f.id == id)
                .map(|f| f.name.clone())
                .unwrap_or_default(),
            Prompt::RenameProject(id) => self
                .workspace
                .projects
                .iter()
                .find(|p| &p.id == id)
                .map(|p| p.name.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
        // **Selected, not just filled.** Rename opens on the current name
        // because the common rename is an edit of it — but a caret parked at
        // the end turns "type the new name" into `Old nameNew name`, which is
        // exactly what happened the first time anyone drove it. Selecting it
        // keeps both: type to replace, click or arrow to edit.
        let end = opening.len();
        self.prompt_field.text = opening;
        self.prompt_field.set_selection(0, end);
        self.prompt_field.focused = true;
        // The search box and the dialog are two different elements; whichever
        // this prompt draws is the one that gets the keyboard.
        self.focus_field = Some(if matches!(prompt, Prompt::Search) {
            "search-input"
        } else {
            "name"
        });
        self.searched = String::new();
        self.prompt = Some(prompt);
        self.menu = None;
    }

    /// Stop typing and change nothing.
    pub(crate) fn dismiss(&mut self) {
        // A dismissed search has to clear its results too, or the grid stays
        // filtered by a term with nothing on screen saying so.
        if self.prompt.as_ref().is_some_and(|p| *p == Prompt::Search) {
            self.found = None;
        }
        self.prompt = None;
        self.prompt_field.text.clear();
        self.prompt_field.focused = false;
        self.searched = String::new();
    }

    /// Commit what was typed.
    pub(crate) fn commit(&mut self) {
        let Some(prompt) = self.prompt.clone() else {
            return;
        };
        let typed = self.prompt_field.text.trim().to_owned();
        // An empty name is a dismissal, not a rename to nothing. The server
        // refuses it too — this is so the person does not have to find out
        // from an error.
        if typed.is_empty() && !matches!(prompt, Prompt::Search) {
            self.dismiss();
            return;
        }

        match prompt {
            Prompt::Search => {
                self.search(typed);
                // The field stays open: a search you cannot amend is a search
                // you have to start again.
                return;
            }
            Prompt::NewProject => self.create_project(typed),
            Prompt::RenameProject(id) => self.rename_project(id, typed),
            Prompt::RenameFile(id) => self.rename_file(id, typed),
            Prompt::NewWorkspace => self.create_workspace(typed),
            Prompt::RenameLayer(_) => self.rename_selection(&typed),
        }
        self.prompt = None;
        self.prompt_field.text.clear();
        self.prompt_field.focused = false;
        self.searched = String::new();
    }

    /// Run the live search when the field has changed since it last ran.
    ///
    /// **Polled rather than pushed.** Rune edits [`State::prompt_field`] in place and
    /// offers no change hook, so the alternative is the view noticing — and a
    /// view that spawns a request is a view with a side effect. The frame hook
    /// is where this belongs.
    pub(crate) fn live_search(&mut self) -> bool {
        if !self.prompt.as_ref().is_some_and(Prompt::live) {
            return false;
        }
        let term = self.prompt_field.text.trim().to_owned();
        if term == self.searched {
            return false;
        }
        self.searched = term.clone();
        self.search(term);
        true
    }
}

/// Collect everything that has come back.
///
/// Called every frame from `main`'s `poll`, like the landing beside it.
pub(crate) fn poll(s: &mut State) -> bool {
    let settled = settle_flights(s);
    collect_task(s) || settled
}

/// Drain the optimistic requests that have answered (D-093).
///
/// **All of them, every frame.** A burst — rename, move, delete — is the
/// normal shape of an optimistic UI, and a single slot would lose every
/// answer but the last, leaving changes on screen that nothing will ever
/// confirm or take back.
fn settle_flights(s: &mut State) -> bool {
    use std::sync::mpsc::TryRecvError;

    let mut done: Vec<(u64, Result<(), String>)> = Vec::new();
    s.flights.retain(|flight| match flight.rx.try_recv() {
        Ok(Ok(())) => {
            done.push((flight.seq, Ok(())));
            false
        }
        Ok(Err(e)) => {
            done.push((flight.seq, Err(format!("{} {e}", flight.change.refusal()))));
            false
        }
        Err(TryRecvError::Empty) => true,
        Err(TryRecvError::Disconnected) => {
            done.push((
                flight.seq,
                Err(format!(
                    "{} It stopped unexpectedly.",
                    flight.change.refusal()
                )),
            ));
            false
        }
    });
    if done.is_empty() {
        return false;
    }
    for (seq, outcome) in done {
        s.settle(seq, outcome);
    }
    // **Once, after the last one lands.** The snapshot is no longer on the
    // critical path — the screen is already right — so it is read when the
    // burst is over rather than after each change in it.
    if s.flights.is_empty() {
        s.refresh();
    }
    true
}

/// Collect a finished dashboard read.
fn collect_task(s: &mut State) -> bool {
    use std::sync::mpsc::TryRecvError;

    let Some(rx) = s.task_rx.as_ref() else {
        return false;
    };
    match rx.try_recv() {
        Ok(Ok(task)) => {
            s.task_rx = None;
            s.busy = false;
            match task {
                Task::Archive(files) => s.archive = files,
                Task::Found(term, files) => s.found = Some((term, files)),
                Task::Memberships(list) => s.memberships = list,
                Task::Invitations(list, can, emailed) => {
                    s.invitations = list;
                    s.team_permission = Some(can);
                    if !emailed {
                        s.trouble = Some(
                            "Invited, and the email could not be sent. Send them the link \
                             yourself, or withdraw and try again."
                                .to_owned(),
                        );
                    }
                }
                Task::Billing(state) => s.billing = Some(*state),
                // **Opened here, on the UI thread, after the call returned.**
                // A browser raised from a worker thread would open even when
                // the call that was meant to produce the link had failed.
                Task::BillingLink(url) => {
                    let _ = std::process::Command::new("open").arg(&url).status();
                }
                Task::Members(list) => s.members = list,
                Task::Switched(session) => s.switched(&session),
            }
            true
        }
        Ok(Err(e)) => {
            s.task_rx = None;
            s.busy = false;
            // **Local-first: not a wall.** The dashboard keeps whatever it
            // was showing and says what failed, rather than emptying itself.
            s.trouble = Some(e.to_string());
            true
        }
        Err(TryRecvError::Empty) => false,
        Err(TryRecvError::Disconnected) => {
            s.task_rx = None;
            s.busy = false;
            s.trouble = Some("That stopped unexpectedly.".to_owned());
            true
        }
    }
}

/// The dashboard's keyboard: move, open, back out.
///
/// Split from `main` at the 800-line cap. `None` means "not a dashboard key"
/// and lets the gallery handle it, so `t` still flips the theme.
///
/// Arrows move the **selection** rather than the screen, which is what they
/// mean in a list; `Enter` opens what is selected; `Escape` backs out of
/// whatever is open. Those three are what any list is expected to answer, and
/// their absence made this screen feel like a picture you could click rather
/// than a list you could use.
pub(crate) fn keys(s: &mut State, key: &rune::Key) -> Option<crate::Handled> {
    use crate::Handled;
    use rune::Key;

    let shown: Vec<String> = crate::home::visible(s)
        .iter()
        .map(|f| f.id.clone())
        .collect();
    match key {
        // **The ladder, one rung per press.** A menu, then a search, then the
        // selection: each is something the person can see, and collapsing two
        // of them into one Escape makes the key feel like it skipped a step.
        // The shortcuts dialog is the first rung, because it is the thing in
        // front of everything else.
        Key::Escape => {
            if s.shortcuts_open {
                s.shortcuts_open = false;
            } else if s.menu.is_some() {
                s.menu = None;
            } else if s.found.is_some() {
                s.found = None;
            } else {
                s.selection = None;
            }
            return Some(Handled::Commit);
        }
        // Grid is two-dimensional, so left and right move too. In list view
        // they do nothing, because there is nothing beside a row.
        Key::Down | Key::Up | Key::Left | Key::Right if !shown.is_empty() => {
            let forward = matches!(key, Key::Down | Key::Right);
            if matches!(key, Key::Left | Key::Right) && s.list {
                return Some(Handled::No);
            }
            let delta: i32 = if forward { 1 } else { -1 };
            let at = s
                .selection
                .as_deref()
                .and_then(|id| shown.iter().position(|f| f == id));
            let next = match at {
                // No selection yet: forward takes the first, back the last.
                None if delta > 0 => 0,
                None => shown.len() - 1,
                Some(i) => {
                    let len = i32::try_from(shown.len()).unwrap_or(i32::MAX);
                    let moved = (i32::try_from(i).unwrap_or(0) + delta).rem_euclid(len);
                    usize::try_from(moved).unwrap_or(0)
                }
            };
            s.selection = Some(shown[next].clone());
            s.menu = None;
            return Some(Handled::Commit);
        }
        // The Menu key and `⇧F10`, which Rune routes here when nothing else
        // takes them. Opens the selection's menu at no particular point, so
        // the rail's own anchor is used instead.
        Key::ContextMenu => {
            if let Some(id) = s.selection.clone() {
                // The Menu key names no point, so the menu goes beside the
                // row's own button — which is where a pointer user would
                // have opened it from too.
                let at = At::Beside(format!("more-{id}"));
                s.menu = Some(if s.shelf == Shelf::Archive {
                    Menu::Archived(id, at)
                } else {
                    Menu::File(id, at)
                });
                return Some(Handled::Commit);
            }
            return Some(Handled::No);
        }
        _ => {}
    }

    None
}

/// The row the selection names, if it still exists.
///
/// Looked up rather than stored: a rename or a move replaces the row, and a
/// cached copy would let a menu act on a file as it was two requests ago.
pub(crate) fn selected_file(s: &State) -> Option<api::FileRow> {
    let id = s.selection.as_deref()?;
    crate::home::visible(s)
        .into_iter()
        .find(|f| f.id == id)
        .cloned()
}

/// Run one of the dashboard's [`crate::keys::Action`]s.
///
/// Separate from [`keys`] because the same action arrives two ways — a key and
/// a menu item — and a menu item that re-implemented the key would be the next
/// thing to drift out of step with it.
pub(crate) fn run(s: &mut State, action: crate::keys::Action) -> crate::Handled {
    use crate::Handled;
    use crate::keys::Action;

    // Every action closes whatever menu invoked it. Leaving it open after a
    // rename prompt opens underneath is the sort of thing nobody reports and
    // everybody notices.
    s.menu = None;
    match action {
        Action::NewFile => s.new_file(),
        Action::NewProject => s.ask(Prompt::NewProject),
        Action::Search => {
            s.place = crate::Place::Dashboard;
            s.ask(Prompt::Search);
        }
        Action::Open => {
            let Some(file) = selected_file(s) else {
                return Handled::No;
            };
            s.activate(&file);
        }
        Action::Rename => {
            let Some(file) = selected_file(s) else {
                return Handled::No;
            };
            s.ask(Prompt::RenameFile(file.id));
        }
        Action::Delete => {
            let Some(file) = selected_file(s) else {
                return Handled::No;
            };
            s.delete_file(file.id);
        }
        Action::GridView => s.list = false,
        Action::ListView => s.list = true,
        Action::Settings => {
            s.place = crate::Place::Settings;
            // Through `open`, so arriving by the shortcut loads what
            // arriving by the nav loads — one path, one set of fetches.
            crate::settings::open(s, s.settings_tab);
        }
        Action::Refresh => s.refresh(),
        Action::Shortcuts => s.shortcuts_open = true,
    }
    Handled::Commit
}
