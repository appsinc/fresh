//! What the dashboard draws: the last server snapshot, with the changes we
//! have made since laid over it (D-093).
//!
//! # The whole idea in three lines
//!
//! ```text
//! server:  the last thing the API said
//! pending: what we have done since, oldest first
//! drawn:   fold(server, pending)
//! ```
//!
//! A click appends to `pending` and the row is on screen in the same frame.
//! The request goes out behind it. When the answer comes the entry is dropped
//! and the snapshot replaced; when it is refused the entry is dropped too, so
//! the row goes back to being whatever the server says it is, and the person
//! is told.
//!
//! # Why a fold and not a local database
//!
//! Storage was never the problem — the metadata is a few hundred rows.
//! *Reconciliation* is, and a database does not help with it. A fold is a pure
//! function of two values, which is why every rule below is tested here with
//! no network, no clock and no runtime.
//!
//! # Why the client mints the ids
//!
//! Because a temporary id is a second problem. With a real `file_…` from
//! [`crate::ids`] the row has its final identity in the first frame: the next
//! click can act on it, the server stores that id, and a retry cannot make a
//! second row (`POST /files` is idempotent on it). Nothing has to be remapped
//! when the answer arrives, because nothing was ever provisional.

use crate::api::{self, FileRow, Project, Workspace};
use crate::host::http::{HostFuture, spawn_async};

/// A request in flight, and the optimistic change waiting on it.
pub(crate) struct Flight {
    pub(crate) seq: u64,
    pub(crate) change: Change,
    pub(crate) rx: std::sync::mpsc::Receiver<Result<(), crate::api::ApiError>>,
}

/// A change made here that the server has not confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    CreateFile {
        id: String,
        name: String,
        project: Option<String>,
    },
    CreateProject {
        id: String,
        name: String,
    },
    RenameFile {
        id: String,
        name: String,
    },
    RenameProject {
        id: String,
        name: String,
    },
    MoveFile {
        id: String,
        project: Option<String>,
    },
    DeleteFile {
        id: String,
    },
    RestoreFile {
        id: String,
        row: Box<FileRow>,
    },
    /// Deleting a project keeps its files and unfiles them, which the fold has
    /// to do too — otherwise the six files in it vanish for a second and come
    /// back when the snapshot lands.
    DeleteProject {
        id: String,
    },
}

impl Change {
    /// What to say when the server refuses it.
    ///
    /// Named for what the person did, not for the endpoint: "Could not rename
    /// that file" is actionable and `PATCH /files/:id failed` is not.
    pub(crate) fn refusal(&self) -> &'static str {
        match self {
            Self::CreateFile { .. } => "Could not create that file.",
            Self::CreateProject { .. } => "Could not create that project.",
            Self::RenameFile { .. } => "Could not rename that file.",
            Self::RenameProject { .. } => "Could not rename that project.",
            Self::MoveFile { .. } => "Could not move that file.",
            Self::DeleteFile { .. } => "Could not delete that file.",
            Self::RestoreFile { .. } => "Could not restore that file.",
            Self::DeleteProject { .. } => "Could not delete that project.",
        }
    }
}

/// One optimistic change, waiting on its request.
#[derive(Debug, Clone)]
pub(crate) struct Pending {
    /// Identifies the request that will settle it.
    pub(crate) seq: u64,
    pub(crate) change: Change,
    /// The snapshot count when the server said yes, if it has.
    ///
    /// **A confirmed change is still applied**, and that is the whole point:
    /// retiring it when the request returned — which is what the first
    /// version did — drops it a full round trip before the snapshot that
    /// contains it arrives, so the row flicks back to the old value and then
    /// forward again.
    pub(crate) confirmed: Option<u64>,
}

/// Whether `server` already says what `change` was trying to say.
///
/// The test for retiring a confirmed change: once the snapshot agrees, the
/// overlay has nothing left to add and dropping it changes nothing on screen.
#[must_use]
pub(crate) fn satisfied(server: &Workspace, change: &Change) -> bool {
    let file = |id: &String| server.files.iter().find(|f| &f.id == id);
    match change {
        Change::CreateFile { id, .. } | Change::RestoreFile { id, .. } => file(id).is_some(),
        Change::CreateProject { id, .. } => server.projects.iter().any(|p| &p.id == id),
        Change::RenameFile { id, name } => file(id).is_some_and(|f| &f.name == name),
        Change::RenameProject { id, name } => server
            .projects
            .iter()
            .any(|p| &p.id == id && &p.name == name),
        Change::MoveFile { id, project } => file(id).is_some_and(|f| &f.project == project),
        Change::DeleteFile { id } => file(id).is_none(),
        Change::DeleteProject { id } => !server.projects.iter().any(|p| &p.id == id),
    }
}

/// The snapshot with `pending` laid over it, oldest first.
///
/// Order matters and is the whole reason this is a fold rather than a merge:
/// create a project, then move a file into it, and the move must see the
/// project the create added.
#[must_use]
pub(crate) fn fold(server: &Workspace, pending: &[Pending], now: u64) -> Workspace {
    let mut w = server.clone();
    for p in pending {
        apply(&mut w, &p.change, now);
    }
    w
}

fn apply(w: &mut Workspace, change: &Change, now: u64) {
    match change {
        Change::CreateFile { id, name, project } => {
            // Guarded because the snapshot may already carry it: between the
            // server storing the row and this entry being dropped there is a
            // frame where both exist, and without this the file flickers into
            // two.
            if !w.files.iter().any(|f| &f.id == id) {
                w.files.insert(
                    0,
                    FileRow {
                        id: id.clone(),
                        name: name.clone(),
                        project: project.clone(),
                        // Now, so it sorts to the top of *Recents* where a
                        // file you just made belongs. The server's own
                        // timestamp replaces it when the snapshot lands.
                        updated_at: now,
                    },
                );
            }
        }
        Change::CreateProject { id, name } => {
            if !w.projects.iter().any(|p| &p.id == id) {
                w.projects.push(Project {
                    id: id.clone(),
                    name: name.clone(),
                });
            }
        }
        Change::RenameFile { id, name } => {
            if let Some(f) = w.files.iter_mut().find(|f| &f.id == id) {
                f.name.clone_from(name);
            }
        }
        Change::RenameProject { id, name } => {
            if let Some(p) = w.projects.iter_mut().find(|p| &p.id == id) {
                p.name.clone_from(name);
            }
        }
        Change::MoveFile { id, project } => {
            if let Some(f) = w.files.iter_mut().find(|f| &f.id == id) {
                f.project.clone_from(project);
            }
        }
        Change::DeleteFile { id } => w.files.retain(|f| &f.id != id),
        Change::RestoreFile { id, row } => {
            if !w.files.iter().any(|f| &f.id == id) {
                w.files.insert(0, (**row).clone());
            }
        }
        Change::DeleteProject { id } => {
            w.projects.retain(|p| &p.id != id);
            // **The files survive**, unfiled — the same promise the API makes
            // (`filesKept`). A fold that dropped them would show the person
            // their work disappearing and then reappearing.
            for f in &mut w.files {
                if f.project.as_deref() == Some(id.as_str()) {
                    f.project = None;
                }
            }
        }
    }
}

// --- how the dashboard uses it -------------------------------------------

impl crate::State {
    /// Redraw the dashboard from the snapshot plus what is still in flight.
    ///
    /// The one place `workspace` is ever written. Everything else changes
    /// `server` or `pending` and calls this.
    pub(crate) fn refold(&mut self) {
        self.workspace = crate::optimistic::fold(&self.server, &self.pending, self.now);
    }

    /// Hand the local MCP server what the dashboard is now showing (D-094).
    ///
    /// **The folded workspace, not the server's snapshot.** An agent asking
    /// what is in the workspace should get the same answer the person is
    /// looking at, pending changes included — anything else would mean the
    /// two of them disagree about a file one of them just made.
    pub(crate) fn publish_to_agent(&self) {
        self.agent.publish(
            &self.memberships,
            self.workspace.me.plan.as_deref(),
            self.workspace.me.workspace_id.as_deref(),
            &self.workspace,
            &self.archive,
        );
    }

    /// A fresh snapshot from the server.
    ///
    /// Pending changes stay on top of it: a refresh that landed while a
    /// rename was in flight must not flash the old name back.
    pub(crate) fn snapshot(&mut self, server: api::Workspace) {
        self.server = server;
        self.snapshots += 1;
        let seen = self.snapshots;
        let server = &self.server;
        self.pending.retain(|p| {
            let Some(at) = p.confirmed else {
                // Still in flight; it stays on top whatever the snapshot says.
                return true;
            };
            if crate::optimistic::satisfied(server, &p.change) {
                return false;
            }
            // **A safety valve, not an optimisation.** A confirmed change the
            // server never reflects — it stored something else, or another
            // window changed it back — would otherwise sit on top of the
            // truth forever. Two snapshots is one that may have been in
            // flight when the answer came, and one that cannot have been.
            seen < at + 2
        });
        self.refold();
    }

    /// Apply `change` now, and send `job` to make it true.
    ///
    /// **The order is the feature.** The row is on screen before the request
    /// leaves, which is the whole of D-093; everything after this is about
    /// being honest when the request does not come back.
    pub(crate) fn optimistic<Fut>(
        &mut self,
        change: crate::optimistic::Change,
        job: impl FnOnce(api::Api) -> Fut,
    ) where
        Fut: HostFuture<Result<(), api::ApiError>>,
    {
        let Some(api) = self.api.clone() else {
            return;
        };
        self.seq += 1;
        let seq = self.seq;
        self.pending.push(crate::optimistic::Pending {
            seq,
            change: change.clone(),
            confirmed: None,
        });
        self.refold();
        self.trouble = None;
        self.flights.push(Flight {
            seq,
            change,
            rx: spawn_async(self.waker.clone(), job(api)),
        });
    }

    /// Put a file on screen that `session::new_file` is about to ask for.
    ///
    /// Separate from [`State::optimistic`] because the request is the
    /// landing's, not ours: it opens the editor as well as creating the row,
    /// so this registers the optimistic half and lets that own the answer.
    pub(crate) fn optimistic_create_file(
        &mut self,
        id: String,
        name: String,
        project: Option<String>,
    ) {
        self.seq += 1;
        self.pending.push(crate::optimistic::Pending {
            seq: self.seq,
            confirmed: None,
            change: Change::CreateFile { id, name, project },
        });
        self.refold();
    }

    /// The server has the file the optimistic card was standing in for.
    pub(crate) fn settled_create(&mut self, row: &api::FileRow) {
        let seen = self.snapshots;
        for p in &mut self.pending {
            if let Change::CreateFile { id, name, project } = &mut p.change
                && *id == row.id
            {
                // **Take the server's name here, not at the next snapshot.**
                // The card said `New file` because the server names it
                // (D-086) and we could not know it yet; this is the moment we
                // learn it, so the card changes once, now, instead of once
                // now and again in a second.
                name.clone_from(&row.name);
                project.clone_from(&row.project);
                p.confirmed = Some(seen);
            }
        }
        self.refold();
    }

    /// The create failed, so the card it drew goes.
    pub(crate) fn failed_create(&mut self) {
        self.pending
            .retain(|p| !matches!(&p.change, Change::CreateFile { .. }));
        self.refold();
    }

    /// Drop a settled change and, when it was refused, say so.
    ///
    /// Dropping is the rollback: the fold stops applying it, so the row goes
    /// back to whatever the server last said it was. Nothing is patched.
    pub(crate) fn settle(&mut self, seq: u64, outcome: Result<(), String>) {
        match outcome {
            // **Confirmed, not retired.** The change stays applied until a
            // snapshot carries it, because the snapshot is a round trip
            // behind and the gap between the two is exactly the flicker.
            Ok(()) => {
                let seen = self.snapshots;
                if let Some(p) = self.pending.iter_mut().find(|p| p.seq == seq) {
                    p.confirmed = Some(seen);
                }
            }
            // Refused: dropping it *is* the rollback.
            Err(why) => {
                self.pending.retain(|p| p.seq != seq);
                // The rollback is silent on the canvas, which is exactly
                // D-59's reason to exist: say it now, keep it in the strip.
                self.toast(crate::toast::Tone::Reject, "That didn't save", why.clone());
                self.trouble = Some(why);
            }
        }
        self.refold();
    }

    /// An id this client mints, which the server will store as-is (D-093).
    pub(crate) fn fresh_id(&self, kind: ids::Kind) -> String {
        let mut random = [0u8; 10];
        getrandom::fill(&mut random).expect("the os random source");
        ids::resource_id(kind, self.now.saturating_mul(1000), random)
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, Pending, fold};
    use crate::api::{FileRow, Me, Project, Workspace};

    /// A fixed clock: a capture whose text changes with the wall clock is a
    /// capture that can never be diffed.
    const NOW: u64 = 1_798_100_000;

    fn file(id: &str, name: &str, project: Option<&str>) -> FileRow {
        FileRow {
            id: id.to_owned(),
            name: name.to_owned(),
            project: project.map(str::to_owned),
            updated_at: 1_798_000_000,
        }
    }

    fn server() -> Workspace {
        Workspace {
            me: Me::default(),
            projects: vec![Project {
                id: "p1".to_owned(),
                name: "Drafts".to_owned(),
            }],
            files: vec![file("f1", "One", Some("p1")), file("f2", "Two", None)],
        }
    }

    fn pending(changes: Vec<Change>) -> Vec<Pending> {
        changes
            .into_iter()
            .enumerate()
            .map(|(i, change)| Pending {
                seq: i as u64,
                change,
                confirmed: None,
            })
            .collect()
    }

    /// Nothing pending draws exactly what the server said.
    #[test]
    fn an_empty_fold_is_the_snapshot() {
        let s = server();
        assert_eq!(fold(&s, &[], NOW), s);
    }

    /// A new file is on screen with its real id, at the top, where a file you
    /// just made belongs.
    #[test]
    fn a_created_file_is_there_at_once() {
        let s = server();
        let w = fold(
            &s,
            &pending(vec![Change::CreateFile {
                id: "file_new".to_owned(),
                name: "Fresh one".to_owned(),
                project: Some("p1".to_owned()),
            }]),
            NOW,
        );
        assert_eq!(w.files.len(), 3);
        assert_eq!(w.files[0].id, "file_new", "newest first");
        assert_eq!(w.files[0].project.as_deref(), Some("p1"));
    }

    /// **The frame where both exist.** Between the server storing the row and
    /// the pending entry being dropped, the snapshot carries it *and* the fold
    /// would add it. Without the guard the file appears twice.
    #[test]
    fn a_create_the_snapshot_already_has_is_not_added_twice() {
        let mut s = server();
        s.files.insert(0, file("file_new", "Fresh one", None));
        let w = fold(
            &s,
            &pending(vec![Change::CreateFile {
                id: "file_new".to_owned(),
                name: "Fresh one".to_owned(),
                project: None,
            }]),
            NOW,
        );
        assert_eq!(w.files.iter().filter(|f| f.id == "file_new").count(), 1);
    }

    /// Order is the point: a move can land in a project the fold created one
    /// entry earlier, which is what makes an offline burst work.
    #[test]
    fn a_move_sees_a_project_an_earlier_change_created() {
        let w = fold(
            &server(),
            &pending(vec![
                Change::CreateProject {
                    id: "p2".to_owned(),
                    name: "Launch".to_owned(),
                },
                Change::MoveFile {
                    id: "f2".to_owned(),
                    project: Some("p2".to_owned()),
                },
            ]),
            NOW,
        );
        assert!(w.projects.iter().any(|p| p.id == "p2"));
        let moved = w.files.iter().find(|f| f.id == "f2").expect("f2");
        assert_eq!(moved.project.as_deref(), Some("p2"));
    }

    /// Deleting a project keeps its files and unfiles them — the promise the
    /// API makes, kept locally too, so nothing flickers.
    #[test]
    fn deleting_a_project_keeps_its_files() {
        let w = fold(
            &server(),
            &pending(vec![Change::DeleteProject {
                id: "p1".to_owned(),
            }]),
            NOW,
        );
        assert!(w.projects.is_empty());
        assert_eq!(w.files.len(), 2, "both files survive");
        assert!(
            w.files.iter().all(|f| f.project.is_none()),
            "and come out of the project"
        );
    }

    /// Two edits to one row land in order, last one winning — which is what
    /// renaming twice before the first answer arrives has to do.
    #[test]
    fn the_last_rename_wins() {
        let w = fold(
            &server(),
            &pending(vec![
                Change::RenameFile {
                    id: "f1".to_owned(),
                    name: "Once".to_owned(),
                },
                Change::RenameFile {
                    id: "f1".to_owned(),
                    name: "Twice".to_owned(),
                },
            ]),
            NOW,
        );
        assert_eq!(w.files.iter().find(|f| f.id == "f1").unwrap().name, "Twice");
    }

    /// **Dropping an entry is the rollback.** A refused rename leaves the row
    /// exactly as the server has it, with nothing else disturbed.
    #[test]
    fn dropping_a_change_restores_what_the_server_said() {
        let s = server();
        let changes = pending(vec![
            Change::RenameFile {
                id: "f1".to_owned(),
                name: "Wrong".to_owned(),
            },
            Change::RenameFile {
                id: "f2".to_owned(),
                name: "Right".to_owned(),
            },
        ]);
        let both = fold(&s, &changes, NOW);
        assert_eq!(both.files[0].name, "Wrong");

        // The first is refused and removed; the second is untouched.
        let rolled = fold(&s, &changes[1..], NOW);
        assert_eq!(rolled.files[0].name, "One", "back to the server's name");
        assert_eq!(rolled.files[1].name, "Right", "and the other still stands");
    }

    /// A change naming a row the snapshot no longer has is a no-op rather than
    /// a panic — the row can be deleted in another window while this is in
    /// flight.
    #[test]
    fn a_change_for_a_row_that_is_gone_does_nothing() {
        let w = fold(
            &server(),
            &pending(vec![
                Change::RenameFile {
                    id: "ghost".to_owned(),
                    name: "Nobody".to_owned(),
                },
                Change::MoveFile {
                    id: "ghost".to_owned(),
                    project: Some("p1".to_owned()),
                },
                Change::DeleteFile {
                    id: "ghost".to_owned(),
                },
            ]),
            NOW,
        );
        assert_eq!(w, server(), "nothing moved");
    }
}
