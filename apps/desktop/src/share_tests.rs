//! D-51: the share modal's state — what opens it, what mints, what repeats.

use super::*;

/// The modal needs a file behind it, minting is once per session, and
/// closing does not forget a minted link.
#[test]
fn the_share_modal_guards_its_states() {
    let mut s = State::default();
    s.open_share();
    assert!(!s.share_open, "no file, no modal");

    crate::scenes::scene_live(&mut s);
    s.file = Some(crate::api::FileRow {
        id: "file_test".to_owned(),
        name: "Endless tundra".to_owned(),
        project: None,
        updated_at: 0,
    });
    s.open_share();
    assert!(s.share_open);

    // No api in a test: minting is a no-op rather than a hang or a panic.
    s.create_share_link();
    assert!(s.share_rx.is_none());
    assert!(!s.poll_share());

    // A link that exists survives a close, so reopening shows it rather
    // than minting a second credential.
    s.share_link = Some("https://view.freshdesign.ai/tok".to_owned());
    s.close_share();
    s.open_share();
    assert_eq!(
        s.share_link.as_deref(),
        Some("https://view.freshdesign.ai/tok"),
    );
    s.create_share_link();
    assert!(s.share_rx.is_none(), "one link per session");
}
