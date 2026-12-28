//! What the overlay has to keep being true from the dashboard's side
//! (D-093).
//!
//! The fold itself is tested in `optimistic.rs` with no state at all; these
//! are about the state machine around it — that a change shows before the
//! network answers, that a refusal rolls it back, and that a snapshot landing
//! mid-flight does not undo what is still in the air.

use super::manage_tests::shell;
use super::{home, optimistic};

/// **The point of the whole thing.** The new name is on screen the moment the
/// call returns — the request is still in flight to an address that will
/// never answer, and the row has already changed.
#[test]
fn a_rename_shows_before_the_network_does_anything() {
    let mut s = shell();
    s.rename_file("f1".to_owned(), "Renamed at once".to_owned());
    // With no client there is no flight, so the change is only in the fold if
    // the fold is what the screen reads.
    assert_eq!(
        home::visible(&s)
            .iter()
            .find(|f| f.id == "f1")
            .map(|f| f.name.as_str()),
        Some("Renamed at once")
    );
}

/// The snapshot does not win over a change still in flight. A refresh that
/// landed mid-rename used to flash the old name back.
#[test]
fn a_refresh_does_not_undo_what_is_still_in_flight() {
    let mut s = shell();
    s.seq += 1;
    s.pending.push(optimistic::Pending {
        seq: s.seq,
        confirmed: None,
        change: optimistic::Change::RenameFile {
            id: "f1".to_owned(),
            name: "Mine".to_owned(),
        },
    });
    s.refold();

    // The server answers with the world as it was before the rename.
    let old = s.server.clone();
    s.snapshot(old);

    assert_eq!(
        s.workspace
            .files
            .iter()
            .find(|f| f.id == "f1")
            .unwrap()
            .name,
        "Mine",
        "the pending change still sits on top"
    );
}

/// **A refusal rolls back and says so.** Silently keeping the change would
/// show a name the server does not have; silently dropping it would look like
/// the click never happened.
#[test]
fn a_refused_change_rolls_back_and_reports() {
    let mut s = shell();
    s.seq += 1;
    let seq = s.seq;
    s.pending.push(optimistic::Pending {
        seq,
        confirmed: None,
        change: optimistic::Change::DeleteFile {
            id: "f1".to_owned(),
        },
    });
    s.refold();
    assert_eq!(s.workspace.files.len(), 2, "gone, optimistically");

    s.settle(seq, Err("Could not delete that file.".to_owned()));
    assert_eq!(s.workspace.files.len(), 3, "and back again");
    assert_eq!(s.trouble.as_deref(), Some("Could not delete that file."));
}

/// One refusal does not take the others with it. A burst is the normal shape
/// of an optimistic UI, and a failure in the middle of one must be local.
#[test]
fn a_refusal_leaves_the_other_pending_changes_alone() {
    let mut s = shell();
    for (i, name) in [("f1", "First"), ("f2", "Second")] {
        s.seq += 1;
        s.pending.push(optimistic::Pending {
            seq: s.seq,
            confirmed: None,
            change: optimistic::Change::RenameFile {
                id: i.to_owned(),
                name: name.to_owned(),
            },
        });
    }
    s.refold();
    let doomed = s.pending[0].seq;

    s.settle(doomed, Err("nope".to_owned()));
    assert_eq!(s.workspace.files[0].name, "Inventive quartz", "rolled back");
    assert_eq!(
        s.workspace.files[1].name, "Second",
        "the other still stands"
    );
}

/// Creating a project mints a real id, so the rail can filter by it before
/// the server has ever heard of it.
#[test]
fn a_created_project_has_a_usable_id_at_once() {
    let mut s = shell();
    s.create_project("Launch".to_owned());

    let made = s
        .workspace
        .projects
        .iter()
        .find(|p| p.name == "Launch")
        .expect("in the rail already");
    assert!(
        made.id.starts_with("fold_"),
        "a real project id, not a placeholder: {}",
        made.id
    );

    // And it can be acted on immediately — the next click must not find a
    // project that does not exist yet.
    s.project = Some(made.id.clone());
    assert!(
        home::visible(&s).is_empty(),
        "an empty project, not a panic"
    );
}

/// **The flicker, pinned shut.** A confirmed rename stays on screen until a
/// snapshot carries it — the answer comes a round trip before the snapshot
/// does, and retiring the change in that gap is what made the name flick back
/// to the old one and then forward again.
#[test]
fn a_confirmed_rename_never_shows_the_old_name_again() {
    let mut s = shell();
    s.rename_file("f1".to_owned(), "Candid-1".to_owned());
    let seq = s.pending[0].seq;
    assert_eq!(s.workspace.files[0].name, "Candid-1");

    // The server says yes. The snapshot has not caught up.
    s.settle(seq, Ok(()));
    assert_eq!(
        s.workspace.files[0].name, "Candid-1",
        "still ours — this is the frame that used to flicker"
    );
    assert_eq!(s.trouble, None);

    // A stale snapshot lands, still carrying the old name. Still no flicker.
    let stale = s.server.clone();
    s.snapshot(stale);
    assert_eq!(s.workspace.files[0].name, "Candid-1", "and still ours");

    // The snapshot catches up, and only then is the change retired.
    let mut caught_up = s.server.clone();
    caught_up.files[0].name = "Candid-1".to_owned();
    s.snapshot(caught_up);
    assert!(s.pending.is_empty(), "retired once it was redundant");
    assert_eq!(s.workspace.files[0].name, "Candid-1", "and nothing moved");
}

/// The same for a create: the card does not blink out between the answer and
/// the snapshot that contains the row.
#[test]
fn a_created_card_never_disappears_before_the_snapshot_has_it() {
    let mut s = shell();
    s.optimistic_create_file("file_made".to_owned(), "Candid valley".to_owned(), None);
    assert_eq!(s.workspace.files.len(), 4);

    // The server answers with the name it chose (D-086).
    let row = crate::api::FileRow {
        id: "file_made".to_owned(),
        name: "Candid valley".to_owned(),
        project: None,
        updated_at: 1_798_000_001,
    };
    s.settled_create(&row);
    assert_eq!(s.workspace.files.len(), 4, "the card is still there");
    assert_eq!(
        s.workspace.files[0].name, "Candid valley",
        "and the name never changed — the client chose it and the server kept it"
    );

    // A snapshot that does not have it yet must not take it away.
    let stale = s.server.clone();
    s.snapshot(stale);
    assert_eq!(s.workspace.files.len(), 4, "still there");

    let mut caught_up = s.server.clone();
    caught_up.files.insert(0, row);
    s.snapshot(caught_up);
    assert!(s.pending.is_empty());
    assert_eq!(s.workspace.files.len(), 4, "and exactly one of it");
}

/// A confirmed change the server never reflects is let go rather than sitting
/// on top of the truth forever.
#[test]
fn a_confirmation_the_server_contradicts_is_eventually_released() {
    let mut s = shell();
    s.rename_file("f1".to_owned(), "Never stored".to_owned());
    let seq = s.pending[0].seq;
    s.settle(seq, Ok(()));

    // Two snapshots that disagree: the first may have been in flight when the
    // answer came, the second cannot have been.
    for _ in 0..2 {
        let unchanged = s.server.clone();
        s.snapshot(unchanged);
    }
    assert!(s.pending.is_empty(), "the server wins in the end");
    assert_eq!(s.workspace.files[0].name, "Inventive quartz");
}
