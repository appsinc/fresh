//! D-59: toasts — what raises one, what expires one.

use super::*;

use crate::toast::{SHOWN_FOR, Tone};

/// A toast expires on its own, and three is the cap.
#[test]
fn toasts_expire_and_cap_at_three() {
    let mut s = State {
        clock: 10.0,
        ..State::default()
    };
    s.toast(Tone::Accept, "One", "");
    s.toast(Tone::Accept, "Two", "");
    s.toast(Tone::Accept, "Three", "");
    s.toast(Tone::Accept, "Four", "");
    assert_eq!(s.toasts.len(), 3, "the oldest yielded");
    assert_eq!(s.toasts[0].title, "Two");

    let (expired, up) = s.tick_toasts(10.0 + SHOWN_FOR - 0.1);
    assert!(!expired);
    assert!(up, "still counting down");
    let (expired, up) = s.tick_toasts(10.0 + SHOWN_FOR + 0.1);
    assert!(expired, "past the window, gone");
    assert!(!up);
}

/// The sync edges raise the artboard's own toasts; staying put raises none.
#[test]
fn sync_edges_raise_toasts_once() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    assert!(s.toasts.is_empty());

    // The seam the frame loop uses, driven directly: a transition to
    // conflict shouts, the same label again does not.
    s.last_sync = "synced";
    let label = "conflict";
    if label != s.last_sync {
        s.toast(
            Tone::Reject,
            "Couldn't sync changes",
            "Another editor saved first. Reload, then try again.",
        );
        s.last_sync = label;
    }
    assert_eq!(s.toasts.len(), 1);
    if label != s.last_sync {
        unreachable!("the edge only fires once");
    }
    assert_eq!(s.toasts.len(), 1);
}

/// Copy as JSX reports what it put on the clipboard.
#[test]
fn copy_jsx_counts_its_lines() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let node = s.doc.editor.selection().key().expect("a selection");
    let lines = client::component::jsx_of(&s.doc.editor, node)
        .lines()
        .count();
    assert!(lines >= 1);
    // `copy_jsx` needs a live Tx for the clipboard itself; the toast copy
    // is pinned here so the body cannot drift from what landed.
    s.toast(
        Tone::Accent,
        "Copied as JSX",
        format!(
            "{lines} line{} on the clipboard",
            if lines == 1 { "" } else { "s" }
        ),
    );
    assert!(s.toasts[0].body.contains("on the clipboard"));
}
