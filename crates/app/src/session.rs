//! What happens after sign-in: the landing, the file, and the way back out.
//!
//! Split from `main.rs` at the 800-line cap. It is a coherent piece anyway:
//! everything here is the shell reacting to `apps/api`, where the rest of
//! `main.rs` is the shell reacting to a person.
//!
//! **Sign-in lands in a document, not in a dashboard** (D-086). A returning
//! person opens their most recent file; a new account has none, so `POST
//! /start` makes the project and the file and this opens the editor on it.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use sync::NativeSocket;

use crate::{State, api, auth, document, signin, spawn};

struct JournalSync {
    path: PathBuf,
    /// Ops currently known to be persisted in `path`.
    persisted: Vec<crdt::Op>,
    /// True once `path` is confirmed absent/empty on disk so idle frames do zero I/O.
    clean: bool,
}

thread_local! {
    /// Optional per-thread journal directory override for tests or explicit paths.
    static JOURNAL_DIR_OVERRIDE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// Last persisted pending op set for the open file, avoiding redundant disk I/O.
    static JOURNAL_SYNC: RefCell<Option<JournalSync>> = const { RefCell::new(None) };
}

/// Run `f` with an explicit journal directory override on the current thread.
///
/// Restores the previous override on return or unwind, so tests never touch `$HOME`.
#[allow(dead_code)]
pub(crate) fn with_journal_dir<R>(dir: Option<PathBuf>, f: impl FnOnce() -> R) -> R {
    struct Guard(Option<PathBuf>);
    impl Drop for Guard {
        fn drop(&mut self) {
            let prev = self.0.take();
            JOURNAL_DIR_OVERRIDE.with(|slot| {
                *slot.borrow_mut() = prev;
            });
            JOURNAL_SYNC.with(|slot| {
                *slot.borrow_mut() = None;
            });
        }
    }
    let prev = JOURNAL_DIR_OVERRIDE.with(|slot| slot.borrow_mut().replace_opt(dir));
    JOURNAL_SYNC.with(|slot| {
        *slot.borrow_mut() = None;
    });
    let _guard = Guard(prev);
    f()
}

trait ReplaceOpt<T> {
    fn replace_opt(&mut self, value: Option<T>) -> Option<T>;
}

impl<T> ReplaceOpt<T> for Option<T> {
    fn replace_opt(&mut self, value: Option<T>) -> Option<T> {
        core::mem::replace(self, value)
    }
}

fn record_journal_state(path: &Path, persisted: Vec<crdt::Op>, clean: bool) {
    JOURNAL_SYNC.with(|slot| {
        *slot.borrow_mut() = Some(JournalSync {
            path: path.to_path_buf(),
            persisted,
            clean,
        });
    });
}

fn pending_ops(doc: &client::Live<NativeSocket>) -> Vec<crdt::Op> {
    doc.link
        .pending()
        .iter()
        .filter_map(|w| w.clone().into_op(w.actor).ok())
        .collect()
}

/// Where the person is, once they are signed in (D-086).
///
/// **Sign-in lands in `Editor`, not in `Dashboard`.** A design tool whose first
/// screen is file management has asked for admin before showing anything; the
/// dashboard is a destination, reachable from the editor, rather than the gate
/// every launch passes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// The canvas, on the file that was opened.
    Editor,
    /// D-06: the workspace, its projects and its files.
    Dashboard,
    /// D-61: the account, reached from the rail.
    Settings,
    /// D-14: members and seats, reached from the rail's invite card.
    Invite,
}

impl State {
    /// Resolve the crash-recovery journal path for the open file, if journaling
    /// is active.
    ///
    /// Returns `None` when no file is open or when `auth_auto` is false and no
    /// explicit journal directory override is configured, keeping headless
    /// scenes and tests completely isolated from `$HOME`.
    pub(crate) fn journal_path(&self) -> Option<PathBuf> {
        let file_id = self.file.as_ref()?.id.as_str();
        let override_dir = JOURNAL_DIR_OVERRIDE.with(|slot| slot.borrow().clone());
        if let Some(dir) = override_dir {
            return crate::journal::path_in(&dir, file_id);
        }
        if !self.auth_auto {
            return None;
        }
        crate::journal::default_path(file_id)
    }

    /// Replay any unacknowledged ops from the open file's crash-recovery
    /// journal into `self.doc` and the local MCP mount.
    ///
    /// Returns the number of replayed ops.
    pub(crate) fn replay_journal(&mut self) -> usize {
        let Some(path) = self.journal_path() else {
            return 0;
        };
        let Ok(recovery) = crate::journal::OpJournal::load_and_repair(&path) else {
            return 0;
        };
        let count = recovery.ops.len();
        if !recovery.ops.is_empty() {
            self.doc.incorporate(&recovery.ops);
            self.agent.record(&recovery.ops);
            record_journal_state(&path, recovery.ops, false);
        } else {
            record_journal_state(&path, Vec::new(), !path.exists());
        }
        count
    }

    /// Append local ops to the open file's crash-recovery journal on disk.
    ///
    /// No-op when no file is open, `ops` is empty, or disk journaling is
    /// disabled (`!self.auth_auto` with no explicit journal directory).
    pub(crate) fn persist_journal_ops(&self, ops: &[crdt::Op]) {
        if ops.is_empty() {
            return;
        }
        let Some(path) = self.journal_path() else {
            return;
        };
        if let Ok(mut journal) = crate::journal::OpJournal::open(path.clone())
            && journal.append_batch(ops).is_ok()
        {
            JOURNAL_SYNC.with(|slot| {
                let mut borrow = slot.borrow_mut();
                match borrow.as_mut() {
                    Some(state) if state.path == path => {
                        state.persisted.extend_from_slice(ops);
                        state.clean = false;
                    }
                    _ => {
                        *borrow = Some(JournalSync {
                            path,
                            persisted: ops.to_vec(),
                            clean: false,
                        });
                    }
                }
            });
        }
    }

    /// Compact or clear the open file's journal to match `self.doc.link.pending()`.
    pub(crate) fn compact_journal(&self) {
        let Some(path) = self.journal_path() else {
            return;
        };
        let pending = pending_ops(&self.doc);
        if crate::journal::OpJournal::compact_path(&path, &pending).is_ok() {
            let clean = pending.is_empty();
            record_journal_state(&path, pending, clean);
        }
    }

    /// Keep the open file's crash-recovery journal synchronized with
    /// `self.doc.link.pending()`: append newly created local ops, compact on
    /// partial acknowledgements, and clear once the server confirms sync.
    pub(crate) fn sync_journal(&self) {
        let Some(path) = self.journal_path() else {
            return;
        };
        let raw_pending = self.doc.link.pending();
        if raw_pending.is_empty() {
            let synced = self.doc.status_label() == "synced";
            let needs_clear = JOURNAL_SYNC.with(|slot| match slot.borrow().as_ref() {
                Some(state) if state.path == path => {
                    !state.persisted.is_empty() || (synced && !state.clean)
                }
                _ => synced && path.exists(),
            });
            if needs_clear && synced {
                self.compact_journal();
            }
            return;
        }

        let current = pending_ops(&self.doc);
        if current.is_empty() {
            return;
        }

        enum Action {
            None,
            Append(usize),
            Compact,
        }

        let action = JOURNAL_SYNC.with(|slot| match slot.borrow().as_ref() {
            Some(state) if state.path == path => {
                if state.persisted == current {
                    Action::None
                } else if current.len() > state.persisted.len()
                    && current[..state.persisted.len()] == state.persisted[..]
                {
                    Action::Append(state.persisted.len())
                } else {
                    Action::Compact
                }
            }
            _ => Action::Compact,
        });

        match action {
            Action::None => {}
            Action::Append(start) => self.persist_journal_ops(&current[start..]),
            Action::Compact => {
                if crate::journal::OpJournal::compact_path(&path, &current).is_ok() {
                    record_journal_state(&path, current, false);
                }
            }
        }
    }

    pub(crate) fn sign_out(&mut self) {
        self.sync_journal();
        let _ = auth::sign_out();
        self.auth = signin::SignIn::Idle;
        self.api = None;
        self.agent.set_api(None);
        self.file = None;
        self.workspace = api::Workspace::default();
        self.memberships.clear();
        self.archive.clear();
        self.found = None;
        self.selection = None;
        self.menu = None;
        self.prompt = None;
        self.prompt_field.text.clear();
        self.trouble = None;
        self.signin = true;
        // Back to a local document. The socket goes with the session: a room
        // still being read by an editor nobody is signed into would be a token
        // outliving its sign-out.
        let (editor, seed) = document::seeded_with_ops();
        self.agent.reset(&seed);
        self.doc = client::Live::new(editor, NativeSocket::offline(), "offline");
    }

    /// Signed in. Ask where to land, and what the dashboard will need.
    ///
    /// Two requests rather than one: the landing is what the person is waiting
    /// for and the workspace is what they will want *next*, so the file opens
    /// without waiting on a list it does not need.
    pub(crate) fn signed_in(&mut self, session: &auth::Session) {
        let api = api::Api::new(session.access_token.clone());
        self.trouble = None;
        self.landing_rx = Some(spawn(self.waker.clone(), {
            let api = api.clone();
            move || api.start()
        }));
        self.workspace_rx = Some(spawn(self.waker.clone(), {
            let api = api.clone();
            move || api.workspace()
        }));
        // **Listen before the first fetch finishes.** A colleague's change
        // between the two would otherwise be missed by exactly the window
        // the fetch takes, and nothing would ever correct it (D-098).
        self.listen(&api);
        self.api = Some(api);
        self.agent.set_api(self.api.clone());
        // The switcher needs the list before it is opened, or the first click
        // on the workspace name shows an empty menu and fills in afterwards.
        self.load_memberships();
    }

    /// A token for a different workspace has arrived (D-089).
    ///
    /// **The open file does not survive this.** It belongs to the workspace
    /// being left, its Durable Object is addressed by a token that no longer
    /// names that workspace, and leaving it on screen would be a canvas the
    /// person can edit and the server will refuse. So the editor goes back to
    /// a local document, exactly as it does at sign-out.
    ///
    /// Everything else scoped to a workspace goes with it: the project filter,
    /// the search, the trash. A filter naming a project in another workspace
    /// is a grid that is empty for a reason nobody can see.
    pub(crate) fn switched(&mut self, session: &auth::Session) {
        self.sync_journal();
        self.api = Some(api::Api::new(session.access_token.clone()));
        self.agent.set_api(self.api.clone());
        self.project = None;
        self.found = None;
        self.archive.clear();
        self.selection = None;
        self.menu = None;
        self.shelf = crate::manage::Shelf::Recents;
        self.trouble = None;

        if self.file.take().is_some() {
            let (editor, seed) = document::seeded_with_ops();
            self.agent.reset(&seed);
            self.doc = client::Live::new(editor, NativeSocket::offline(), "offline");
        }

        // The rail's name comes from `/me`, which is workspace-scoped, so it
        // has to be re-read or the switcher would say one thing and the
        // heading another.
        self.refresh();
        self.load_memberships();
    }

    /// Open the workspace's live channel.
    ///
    /// Replacing the feed drops the old one, which asks its thread to stop:
    /// switching workspace must not leave an ear on the one you left.
    pub(crate) fn listen(&mut self, api: &api::Api) {
        let waker = self.waker.clone();
        self.feed = sync::WorkspaceFeed::connect(&api.events_url(), Some(api.token()), move || {
            if let Some(wake) = waker.as_ref() {
                wake();
            }
        });
    }

    /// Act on whatever the workspace's channel has said, and keep the local
    /// crash-recovery journal in sync with unacknowledged ops.
    ///
    /// Returns whether anything was asked for, so the frame is drawn.
    pub(crate) fn live(&mut self) -> bool {
        self.sync_journal();
        let slices = self.feed.drain();
        if slices.is_empty() {
            return false;
        }
        for slice in slices {
            match slice {
                sync::workspace::Slice::Files => {
                    self.refresh();
                    // The trash is a separate list and goes stale with the
                    // rest of it, but only when somebody is looking at it.
                    if self.shelf == crate::manage::Shelf::Archive {
                        self.load_archive();
                    }
                }
                sync::workspace::Slice::Team => {
                    self.load_members();
                    self.load_invitations();
                }
                sync::workspace::Slice::Billing => {
                    self.load_billing();
                    // A plan change moves the rail's chip too, and that comes
                    // from `/me` rather than from the billing endpoint.
                    self.load_memberships();
                }
            }
        }
        true
    }

    /// Ask again for what the dashboard draws.
    ///
    /// Called after opening, because a file that was just created is not in
    /// the list that was fetched before it existed, and a dashboard missing
    /// the file you are looking at is the kind of wrong that costs trust in
    /// everything else on the screen.
    pub(crate) fn refresh(&mut self) {
        let Some(api) = self.api.clone() else {
            return;
        };
        self.workspace_rx = Some(spawn(self.waker.clone(), move || api.workspace()));
    }

    /// Make a file and open it.
    ///
    /// The server names it (D-086), so this sends no name, and it lands in
    /// whichever project the dashboard is showing, because that is where the
    /// person is looking.
    pub(crate) fn new_file(&mut self) {
        // **The card is on screen before this function returns** (D-093).
        // The id is ours, so the row it draws and the row the server stores
        // are the same row: no temporary id, nothing to remap.
        let id = self.fresh_id(ids::Kind::File);
        // **The client names it too, from the same vocabulary the server
        // uses** (`ids::file_name`, D-086). Without this the card reads
        // `New file` for the round trip and then changes to the real name:
        // no gap, but still two states where there should be one. Sending
        // the name means the card is right in the first frame and never
        // changes again.
        let mut seed = [0u8; 16];
        getrandom::fill(&mut seed).expect("the os random source");
        let name = ids::file_name(u128::from_le_bytes(seed));
        let project = self.project.clone();
        self.create_file_with(id, name, project);
    }

    /// Make a file whose id and name are already decided.
    ///
    /// Split out of [`Self::new_file`] so an agent's `create_file` lands here
    /// too (D-094). **The id is the caller's**: the MCP host minted it and
    /// already returned it, so the row the agent was told about and the row
    /// that appears have to be the same row.
    pub(crate) fn create_file_with(&mut self, id: String, name: String, project: Option<String>) {
        let Some(api) = self.api.clone() else {
            return;
        };
        let (id, name, project) = (id, name, project);
        self.optimistic_create_file(id.clone(), name.clone(), project.clone());

        // The editor still waits for the answer, and that is deliberate: the
        // document lives in a Durable Object the socket reaches through
        // `GET /files/:id`, so connecting before the row exists would be
        // guessing at a room nobody has made. The *list* is instant; opening
        // costs the one round trip it genuinely needs.
        self.landing_rx = Some(spawn(self.waker.clone(), move || {
            api.create_file(&id, &name, project.as_deref())
                .map(|file| api::Landing {
                    file,
                    created: true,
                })
        }));
    }

    /// Open a file: a socket to its Durable Object, and an empty document for
    /// the room to fill, replaying any unacknowledged ops from its local
    /// crash-recovery journal.
    ///
    /// **Empty, not seeded.** What is in the file is whatever the room says is
    /// in it; opening on a local fixture would show the person a document that
    /// is about to be replaced, and for one frame they would be looking at
    /// somebody else's artwork.
    pub(crate) fn open(&mut self, file: api::FileRow) {
        let Some(api) = self.api.clone() else {
            return;
        };
        let url = api.document_url(&file.id);
        let mut socket = NativeSocket::connect(&url, Some(api.token()));
        // Without this the room's messages sit in the inbox until something
        // else causes a frame: a document that updates only when you touch it
        // (`handoff.md`), which reads as a broken network and is not one.
        if let Some(waker) = self.waker.clone() {
            socket.on_message(std::sync::Arc::new(move || waker()));
        }

        // The room assigns the actor; `LOCAL_ACTOR` is what an optimistic
        // local edit carries until it does (D-062).
        let mut doc = client::Live::new(client::Editor::new(sync::LOCAL_ACTOR), socket, url);
        doc.set_name(
            self.workspace
                .me
                .name
                .clone()
                .unwrap_or_else(|| "Editor".to_owned()),
        );
        doc.connect();

        // The agent sees the document the designer opened, and nothing of the
        // one they left.
        self.agent.reset(&[]);
        self.doc = doc;
        self.file = Some(file);
        self.replay_journal();
        self.refresh();
        self.signin = false;
        self.live = true;
        self.place = Place::Editor;
        if let Some(pending) = self.pending_import.take() {
            self.apply_pending_import(pending);
        }
        self.edits += 1;
    }
}

/// Collect the landing, and open what it names (D-086).
///
/// Called every frame from `main`'s `poll`.
pub(crate) fn landing(s: &mut State) -> bool {
    use std::sync::mpsc::TryRecvError;

    let Some(rx) = s.landing_rx.as_ref() else {
        return false;
    };
    match rx.try_recv() {
        Ok(Ok(landing)) => {
            s.landing_rx = None;
            // The file is opened (its socket connects and it takes the second
            // tab) and then the dashboard is put in front of it (D-087).
            //
            // **Both, not either.** D-086 landed in the file and D-087 reverses
            // that; what makes the reversal cheap is that the editor is still
            // *there*, one click away in the tab bar, rather than a navigation
            // away. Opening it here is what buys that.
            // The row the fold drew is now the server's, so the optimistic
            // entry for it goes: the snapshot that follows carries the real
            // name and timestamp.
            s.settled_create(&landing.file);
            let imported = s.pending_import.is_some();
            s.open(landing.file);
            if !imported {
                s.place = Place::Dashboard;
            }
            true
        }
        Ok(Err(e)) => {
            // **Local-first: this is not a wall.** The gate clears and the
            // trouble is shown, rather than leaving somebody looking at a
            // sign-in screen that has already succeeded.
            //
            // **And it lands on the dashboard, not the editor** (D-087). The
            // first version left `place` wherever it was (`Editor` by default),
            // so a failed `/start` dropped the person into a canvas holding
            // a *local seeded fixture* called `Untitled`, with somebody else's
            // checkout page in it. That reads as "the app is broken and also
            // showing me a document I have never seen", when the truth is one
            // request failed. The dashboard can say so and still be useful.
            s.landing_rx = None;
            s.pending_import = None;
            // The optimistic card has to go with it, or a file that was never
            // made sits in the list until the next refresh.
            s.failed_create();
            s.trouble = Some(e.to_string());
            s.signin = false;
            s.live = true;
            s.place = Place::Dashboard;
            true
        }
        Err(TryRecvError::Empty) => false,
        Err(TryRecvError::Disconnected) => {
            s.landing_rx = None;
            s.pending_import = None;
            s.trouble = Some("Opening your file stopped unexpectedly.".to_owned());
            true
        }
    }
}

/// Collect what the dashboard draws.
pub(crate) fn workspace(s: &mut State) -> bool {
    use std::sync::mpsc::TryRecvError;

    let Some(rx) = s.workspace_rx.as_ref() else {
        return false;
    };
    match rx.try_recv() {
        Ok(Ok(workspace)) => {
            // One clock reading per fetch, so every row in a redraw measures
            // against the same instant.
            s.now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            // The editor announces the person by name once there is one.
            if let Some(name) = workspace.me.name.clone() {
                s.doc.set_name(name);
            }
            s.snapshot(workspace);
            s.workspace_rx = None;
            // **After the workspace, never before it.** `load_members` needs
            // the workspace id, and at sign-in time there is not one yet, so
            // calling it there was a silent no-op and `Shared with` stayed
            // empty on every row.
            s.load_members();
            // **And whatever Settings is showing, for the same reason.**
            // Opening Team before this landed meant `load_invitations` found
            // no workspace id, returned, and never ran again: the section sat
            // in its read-only state forever and read as "you are not allowed
            // to invite people" rather than "this has not loaded".
            if s.place == crate::Place::Settings {
                crate::settings::Tab::load(s, s.settings_tab);
            }
            true
        }
        // A dashboard nobody has asked for yet: worth a line in the log and
        // not worth a screen. The landing above is the one being waited on.
        Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
            s.workspace_rx = None;
            false
        }
        Err(TryRecvError::Empty) => false,
    }
}
