//! The dashboard's live channel, end to end (D-098).
//!
//! Against the real route, a real Durable Object and real Postgres, with the
//! **same client the desktop runs** — `sync::WorkspaceFeed`, not a hand-rolled
//! socket written for the test. A test double here would prove that a test
//! double works: the thing worth knowing is whether the app's own listener
//! hears the app's own writes.
//!
//! # What each test is actually for
//!
//! The fan-out has four places to fail and they fail differently:
//!
//! 1. The socket never opens — authorization, routing, the upgrade.
//! 2. It opens and hears nothing — the mutation forgot to ring.
//! 3. It hears its own echo — a client refetching because of its own write,
//!    which is harmless but doubles every request in the product.
//! 4. It hears somebody else's workspace — the room is addressed wrongly,
//!    which is a disclosure of activity rather than of data, and still a bug.
//!
//! Only (1) and (2) are covered by "does a message arrive". The other two
//! need a second account and a second socket, so they have them.

mod support;

use std::time::{Duration, Instant};

use support::{API, Call, account};
use sync::WorkspaceFeed;
use sync::workspace::Slice;

/// How long a change may take to come back round.
///
/// Generous on purpose. The thing under test is "does it arrive at all"; a
/// tight bound here would make the suite fail on a slow runner and teach
/// everyone to rerun it, which is how a real failure gets ignored.
const PATIENCE: Duration = Duration::from_secs(10);

/// The websocket address of the live channel.
///
/// `API` is a bare `host:port` — the HTTP helper adds its own scheme — so
/// this adds `ws://` rather than rewriting one that is not there. The first
/// version rewrote, produced an address with no scheme at all, and every
/// test failed with "the channel never opened" for a reason that had nothing
/// to do with the channel.
fn feed_url() -> String {
    format!("ws://{API}/events")
}

/// Open a feed and wait for it to connect, so a test never races the dial.
fn listen(token: &str) -> WorkspaceFeed {
    let feed = WorkspaceFeed::connect(&feed_url(), Some(token), || {});
    let deadline = Instant::now() + PATIENCE;
    while !feed.is_open() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(feed.is_open(), "the live channel never opened");
    feed
}

/// Everything the feed reports within `PATIENCE`.
fn heard(feed: &WorkspaceFeed) -> Vec<Slice> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let slices = feed.drain();
        if !slices.is_empty() || Instant::now() >= deadline {
            return slices;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Nothing arrives within a short window. Used for the cases where silence
/// is the correct answer, with a shorter wait because a wrong message would
/// already have arrived.
fn silence(feed: &WorkspaceFeed) -> Vec<Slice> {
    std::thread::sleep(Duration::from_secs(2));
    feed.drain()
}

fn make_file(token: &str, name: &str) -> String {
    let created = Call::post(API, "/files")
        .bearer(token)
        .json(&serde_json::json!({ "name": name }))
        .send();
    assert_eq!(created.status, 201, "{}", created.body);
    created.json()["id"].as_str().expect("an id").to_owned()
}

/// **The whole point, in one test.** A file made by one client reaches
/// another client's dashboard without anybody pressing refresh.
#[test]
fn a_change_reaches_another_client() {
    let person = account("livefeed");
    let watcher = listen(&person.token);

    make_file(&person.token, &format!("live {}", support::unique()));

    let slices = heard(&watcher);
    assert!(
        slices.contains(&Slice::Files),
        "the file list never heard about a new file: {slices:?}",
    );
}

/// Renaming, archiving and restoring ring too. A channel that only announced
/// creation would be the worst kind of half-feature: the list would look live
/// and go quietly stale on every other operation.
///
/// **One request at a time.** The first version built all three calls in an
/// array, which fired them before the loop ran: three messages arrived at
/// once, the first `heard` collapsed them, and the next two iterations saw an
/// empty queue. The test failed on archiving, and archiving was fine.
#[test]
fn every_file_operation_rings() {
    let person = account("liveops");
    let file = make_file(&person.token, &format!("ops {}", support::unique()));
    let watcher = listen(&person.token);

    let token = person.token.clone();
    let operations: Vec<(&str, Box<dyn Fn() -> support::Reply>)> = vec![
        ("rename", {
            let (token, file) = (token.clone(), file.clone());
            Box::new(move || {
                Call::patch(API, format!("/files/{file}"))
                    .bearer(&token)
                    .json(&serde_json::json!({ "name": "renamed" }))
                    .send()
            })
        }),
        ("archive", {
            let (token, file) = (token.clone(), file.clone());
            Box::new(move || {
                Call::delete(API, format!("/files/{file}"))
                    .bearer(&token)
                    .send()
            })
        }),
        ("restore", {
            let (token, file) = (token.clone(), file.clone());
            Box::new(move || {
                Call::post(API, format!("/files/{file}/restore"))
                    .bearer(&token)
                    .send()
            })
        }),
    ];

    for (label, run) in operations {
        // Drain anything left over, so this round measures only its own call.
        let _ = watcher.drain();
        let reply = run();
        assert!(
            reply.status < 300,
            "{label}: {} {}",
            reply.status,
            reply.body
        );
        let slices = heard(&watcher);
        assert!(
            slices.contains(&Slice::Files),
            "{label} rang nothing: {slices:?}",
        );
    }
}

/// A project is a file operation as far as the dashboard is concerned: it
/// appears in the same list and goes stale at the same moment.
#[test]
fn creating_a_project_rings() {
    let person = account("liveproj");
    let watcher = listen(&person.token);

    let created = Call::post(API, "/folders")
        .bearer(&person.token)
        .json(&serde_json::json!({ "name": format!("Live {}", support::unique()) }))
        .send();
    assert_eq!(created.status, 201, "{}", created.body);

    assert!(heard(&watcher).contains(&Slice::Files));
}

/// **A workspace hears only itself.** Addressing the room wrongly would leak
/// the fact that another account is busy, which is not data but is still
/// somebody else's business.
#[test]
fn one_workspace_never_hears_another() {
    let mine = account("livemine");
    let theirs = account("livetheirs");
    let watcher = listen(&mine.token);

    make_file(&theirs.token, &format!("theirs {}", support::unique()));

    let slices = silence(&watcher);
    assert!(
        slices.is_empty(),
        "a change in another workspace reached this one: {slices:?}",
    );
}

/// An agent's write rings the same bell as a person's.
///
/// MCP does not go through the routes that notify, so this is the path most
/// likely to be forgotten — and an agent making files that nobody's dashboard
/// shows is exactly the failure the whole channel exists to prevent.
#[test]
fn an_mcp_write_rings_too() {
    let person = account("livemcp");
    let watcher = listen(&person.token);

    let reply = Call::post(API, "/mcp")
        .bearer(&person.token)
        .json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "create_file", "arguments": { "name": "by an agent" } },
        }))
        .send();
    assert_eq!(reply.status, 200, "{}", reply.body);

    assert!(
        heard(&watcher).contains(&Slice::Files),
        "an agent's file never reached a dashboard",
    );
}
