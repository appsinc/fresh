//! D-49 / D-50: the fold, the pin numbers, the guards, the escape order.

use super::{Filter, ago};
use crate::State;

fn row(
    id: &str,
    parent: Option<&str>,
    author: &str,
    resolved: bool,
    at: u64,
) -> crate::api::CommentRow {
    crate::api::CommentRow {
        id: id.to_owned(),
        parent_id: parent.map(ToOwned::to_owned),
        author_id: author.to_lowercase(),
        author: author.to_owned(),
        node_id: None,
        body: format!("{id} body"),
        via_agent: false,
        resolved,
        created_at: at,
    }
}

fn with_comments() -> State {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    s.comments = vec![
        row("a", None, "Mira", false, 100),
        row("a1", Some("a"), "Puru", false, 200),
        row("b", None, "Theo", true, 300),
        row("c", None, "Puru", false, 400),
    ];
    s
}

/// A reply is a comment with a parent, and the fold keeps it under its
/// root; the pin number is the root's place among *all* threads, so a
/// filter or a resolution cannot renumber the pins on the canvas.
#[test]
fn threads_fold_and_pins_keep_their_numbers() {
    let s = with_comments();

    let all = s.threads(Filter::All);
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].root.id, "a");
    assert_eq!(all[0].replies.len(), 1);
    assert_eq!(all[0].number, 1);
    assert_eq!(all[1].number, 2);
    assert_eq!(all[2].number, 3);

    let open = s.threads(Filter::Open);
    assert_eq!(open.len(), 2, "the resolved thread is filtered out");
    // "c" is the third thread ever started; hiding "b" must not renumber it.
    assert_eq!(open[1].root.id, "c");
    assert_eq!(open[1].number, 3);

    let resolved = s.threads(Filter::Resolved);
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].root.id, "b");
    assert_eq!(resolved[0].number, 2);
}

/// The short age the thread prints beside a name.
#[test]
fn ages_read_the_way_the_artboard_prints_them() {
    let now = 1_000_000;
    assert_eq!(ago(now, now), "now");
    assert_eq!(ago(now - 59, now), "now");
    assert_eq!(ago(now - 120, now), "2m");
    assert_eq!(ago(now - 7_200, now), "2h");
    assert_eq!(ago(now - 100_000, now), "yesterday");
    assert_eq!(ago(now - 300_000, now), "3 days ago");
    assert_eq!(ago(0, now), "now");
}

/// No file, no sidebar; no api, posting is a clean no-op that keeps the
/// text rather than eating it.
#[test]
fn the_guards_hold_without_a_server() {
    let mut s = State::default();
    s.open_comments();
    assert!(!s.comments_open, "no file, no sidebar");

    let mut s = with_comments();
    s.file = Some(crate::api::FileRow {
        id: "file_t".to_owned(),
        name: "T".to_owned(),
        project: None,
        updated_at: 0,
    });
    s.open_comments();
    assert!(s.comments_open);
    assert!(s.comments_rx.is_none(), "no api, no fetch in flight");

    s.show_thread("a");
    s.comment_field.text = "kept".to_owned();
    s.post_comment();
    assert!(s.comment_writes.is_empty());
    assert_eq!(s.comment_field.text, "kept", "a failed post eats nothing");
}

/// Escape closes the popover first and the sidebar second: two gestures,
/// matching how far each one opened.
#[test]
fn escape_unwinds_comments_in_two_steps() {
    use rune::{Key, KeyEvent, Mods};
    let mut s = with_comments();
    s.file = Some(crate::api::FileRow {
        id: "file_t".to_owned(),
        name: "T".to_owned(),
        project: None,
        updated_at: 0,
    });
    s.open_comments();
    s.show_thread("a");

    let esc = KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    };
    assert_eq!(crate::input::chords(&mut s, &esc), Some(true));
    assert!(s.open_thread.is_none(), "the popover goes first");
    assert!(s.comments_open, "the sidebar stays for now");
    assert_eq!(crate::input::chords(&mut s, &esc), Some(true));
    assert!(!s.comments_open, "the second escape puts it away");
}

/// The comment tool is a real tool now: `C` arms it, and a canvas press
/// with it opens the composer on what was hit.
#[test]
fn c_arms_the_comment_tool_and_a_press_composes() {
    use rune::{Key, KeyEvent, Mods};
    let mut s = with_comments();
    s.file = Some(crate::api::FileRow {
        id: "file_t".to_owned(),
        name: "T".to_owned(),
        project: None,
        updated_at: 0,
    });
    let c = KeyEvent {
        key: Key::Text("c".into()),
        mods: Mods::default(),
    };
    assert_eq!(crate::input::chords(&mut s, &c), Some(true));
    assert_eq!(s.tool, crate::tools::Tool::Comment);

    // A press somewhere over the canvas: the composer opens even when the
    // hit test finds nothing, as a file-level comment.
    s.pointer = Some((200.0, 200.0));
    s.press_canvas(&mut rune::Tx::default());
    assert!(s.composing.is_some(), "the composer is up");
    assert!(s.comments_open, "and the sidebar came with it");
}
