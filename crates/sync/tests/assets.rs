//! The asset upload queue: place offline, reconnect, drain (0045).
//!
//! The same contract `tests/offline.rs` holds for ops, held for uploads:
//! placing an image with no connection queues the upload and loses nothing,
//! reconnecting drains it, and a failure mid-drain keeps what did not land.
//! No socket here either; the uploader is the injected seam, and these
//! tests drive it with both ends in the process.

use sync::{AssetQueue, PendingUpload, UploadError};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

fn upload(file: &str, name: &str, seed: u8) -> PendingUpload {
    PendingUpload {
        file: file.to_owned(),
        name: name.to_owned(),
        content_type: "image/png".to_owned(),
        bytes: vec![seed; 8],
    }
}

/// The case the queue exists for: everything placed offline is still owed.
#[test]
fn placing_offline_queues_and_loses_nothing() {
    let mut queue = AssetQueue::new();
    queue.record(upload("file_1", "aa.png", 1));
    queue.record(upload("file_1", "bb.png", 2));

    // The link is down: every attempt reports offline.
    let drained = queue.drain(|_| Err(UploadError::Offline));
    assert!(drained.uploaded.is_empty());
    assert_eq!(queue.pending().len(), 2, "nothing was lost");
}

#[test]
fn reconnecting_drains_the_queue_oldest_first() {
    let mut queue = AssetQueue::new();
    queue.record(upload("file_1", "aa.png", 1));
    queue.record(upload("file_1", "bb.png", 2));

    let mut seen = Vec::new();
    let drained = queue.drain(|pending| {
        seen.push(pending.name.clone());
        Ok(())
    });

    assert_eq!(seen, ["aa.png", "bb.png"], "oldest first");
    assert_eq!(drained.uploaded, ["aa.png", "bb.png"]);
    assert!(queue.pending().is_empty(), "the queue drained");
}

/// Losing the link mid-drain keeps the rest: offline is the link's state,
/// not the upload's, and the next reconnect picks up where this one stopped.
#[test]
fn a_link_lost_mid_drain_keeps_the_rest_queued() {
    let mut queue = AssetQueue::new();
    queue.record(upload("file_1", "aa.png", 1));
    queue.record(upload("file_1", "bb.png", 2));
    queue.record(upload("file_1", "cc.png", 3));

    let mut attempts = 0;
    let drained = queue.drain(|_| {
        attempts += 1;
        if attempts == 2 {
            Err(UploadError::Offline)
        } else {
            Ok(())
        }
    });

    assert_eq!(drained.uploaded, ["aa.png"]);
    assert_eq!(
        queue.pending().len(),
        2,
        "the failed upload and everything after it survive"
    );
    assert_eq!(queue.pending()[0].name, "bb.png");

    // The link returns: the remainder drains.
    let drained = queue.drain(|_| Ok(()));
    assert_eq!(drained.uploaded, ["bb.png", "cc.png"]);
    assert!(queue.pending().is_empty());
}

/// A refusal is the server answering, so it is dropped with its reason
/// rather than retried into the same refusal forever.
#[test]
fn a_refusal_is_dropped_with_its_reason_and_the_drain_continues() {
    let mut queue = AssetQueue::new();
    queue.record(upload("file_1", "aa.png", 1));
    queue.record(upload("file_1", "bb.png", 2));

    let drained = queue.drain(|pending| {
        if pending.name == "aa.png" {
            Err(UploadError::Refused(
                "images are capped at 10 MB".to_owned(),
            ))
        } else {
            Ok(())
        }
    });

    assert_eq!(drained.uploaded, ["bb.png"]);
    assert_eq!(
        drained.refused,
        [("aa.png".to_owned(), "images are capped at 10 MB".to_owned())]
    );
    assert!(
        queue.pending().is_empty(),
        "a refusal does not wedge the queue"
    );
}

/// The name is content-addressed, so placing the same image twice owes the
/// server exactly one upload.
#[test]
fn the_same_bytes_placed_twice_queue_once() {
    let mut queue = AssetQueue::new();
    queue.record(upload("file_1", "aa.png", 1));
    queue.record(upload("file_1", "aa.png", 1));
    assert_eq!(queue.pending().len(), 1);

    // A different file is a different authorization path, so it queues.
    queue.record(upload("file_2", "aa.png", 1));
    assert_eq!(queue.pending().len(), 2);
}
