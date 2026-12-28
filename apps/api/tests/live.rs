//! `apps/api` against the real stack — its first tests of any kind.
//!
//! Real Postgres from `docker/compose.yml`, a real Durable Object under
//! `wrangler dev`, and tokens minted by the real `apps/auth`. Nothing is
//! mocked, because a mocked Durable Object proves nothing about the system we
//! ship (`AGENTS.md`, **Testing**).
//!
//! Start the stack with `just dev-up`. These panic rather than skip when it is
//! absent — a silently skipped suite reads exactly like a passing one.
//!
//! **What this covers that no other suite could.** `crates/store` tests the SQL
//! against Postgres and `crates/apiauth` tests token verification in isolation;
//! both pass today. What neither can see is the Worker: the Hyperdrive socket,
//! the `AUTH` service binding, the router, the extractor, and the Durable
//! Object actually holding a CRDT. Every one of those is exercised here, and
//! three of them had never run at all.

mod support;

use serde_json::json;
use support::{API, AUTH, Call, account, token_for};

// --- the stack itself -------------------------------------------------------

#[test]
fn the_api_is_up() {
    let reply = Call::get(API, "/health").send();
    assert_eq!(reply.status, 200, "{}", reply.body);
}

#[test]
fn the_metadata_a_harness_discovers_names_the_real_auth_server() {
    // Served unauthenticated on purpose: a client with no token has to be able
    // to read it (RFC 9728).
    let reply = Call::get(API, "/.well-known/oauth-protected-resource").send();
    assert_eq!(reply.status, 200, "{}", reply.body);
    let body = reply.json();
    assert_eq!(body["resource"], "http://localhost:8788/mcp");
    assert_eq!(body["authorization_servers"][0], "http://localhost:8787");
}

// --- the extractor, against tokens apps/auth really minted ------------------

#[test]
fn a_request_with_no_token_is_refused() {
    let reply = Call::get(API, "/files").send();
    assert_eq!(reply.status, 401, "{}", reply.body);
}

#[test]
fn a_garbage_token_is_refused_rather_than_crashing_the_worker() {
    let reply = Call::get(API, "/files").bearer("not-a-jwt").send();
    assert_eq!(reply.status, 401, "{}", reply.body);
    // Still alive afterwards: a panic in the extractor would take the isolate
    // with it and the next request would fail too.
    assert_eq!(Call::get(API, "/health").send().status, 200);
}

#[test]
fn a_real_token_identifies_its_owner() {
    // **The service binding, exercised.** Verifying this signature means
    // `apps/api` fetched the JWKS from `apps/auth` over the binding (D-031).
    // That path had never run outside a unit test with a hand-made key set.
    let person = account("me");
    let reply = Call::get(API, "/me").bearer(&person.token).send();
    assert_eq!(reply.status, 200, "{}", reply.body);

    let body = reply.json();
    assert_eq!(body["user"], person.user_id);
    // Export is never gated, in any role or plan (D-040).
    assert_eq!(body["may"]["export"], json!(true));
}

#[test]
fn a_token_minted_for_one_person_does_not_identify_another() {
    let a = account("alice");
    let b = account("bob");
    let reply = Call::get(API, "/me").bearer(&a.token).send();
    assert_eq!(reply.json()["user"], a.user_id);
    assert_ne!(reply.json()["user"], b.user_id);
}

#[test]
fn a_tampered_token_is_refused() {
    // Flip the payload and keep the signature. Ed25519 verification is the
    // whole security model of local verification (D-045).
    let person = account("tamper");
    let mut parts: Vec<&str> = person.token.split('.').collect();
    assert_eq!(parts.len(), 3, "a JWT has three parts");
    let forged = format!("{}X", parts[1]);
    parts[1] = &forged;
    let reply = Call::get(API, "/me").bearer(&parts.join(".")).send();
    assert_eq!(reply.status, 401, "{}", reply.body);
}

// --- files: the Worker, Hyperdrive and Postgres together --------------------

#[test]
fn a_file_can_be_created_listed_and_read_back() {
    let person = account("files");
    let name = format!("Test file {}", support::unique());

    let created = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": name }))
        .send();
    // 201, not 200: the route creates a thing and says so.
    assert_eq!(created.status, 201, "{}", created.body);
    let id = created.json()["id"].as_str().expect("an id").to_owned();

    // Read back by id. This is Postgres through Hyperdrive, inside the Worker.
    let fetched = Call::get(API, format!("/files/{id}"))
        .bearer(&person.token)
        .send();
    assert_eq!(fetched.status, 200, "{}", fetched.body);
    assert_eq!(fetched.json()["name"], json!(name));

    let listed = Call::get(API, "/files").bearer(&person.token).send();
    assert_eq!(listed.status, 200, "{}", listed.body);
    let found = listed.json()["files"]
        .as_array()
        .expect("a files array")
        .iter()
        .any(|f| f["id"] == json!(id));
    assert!(found, "the created file must be listed: {}", listed.body);
}

#[test]
fn somebody_elses_file_is_not_found_rather_than_forbidden() {
    // 404, not 403: telling an unauthorized caller a file *exists* turns an id
    // guess into a confirmation.
    let owner = account("owner");
    let stranger = account("stranger");

    let created = Call::post(API, "/files")
        .bearer(&owner.token)
        .json(&json!({ "name": "Private" }))
        .send();
    let id = created.json()["id"].as_str().expect("an id").to_owned();

    let reply = Call::get(API, format!("/files/{id}"))
        .bearer(&stranger.token)
        .send();
    assert_eq!(reply.status, 404, "{}", reply.body);
}

// --- the Durable Object, which had never been reached by a test -------------

#[test]
fn an_mcp_call_reaches_the_durable_object_and_lists_the_same_tools() {
    let person = account("mcp");
    let created = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "MCP target" }))
        .send();
    let id = created.json()["id"].as_str().expect("an id").to_owned();

    let reply = Call::post(API, format!("/files/{id}/mcp"))
        .bearer(&person.token)
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .send();
    assert_eq!(reply.status, 200, "{}", reply.body);

    // Against the crate's own list, not a copy written here: this fails if the
    // remote transport ever serves a different surface (D-020).
    for name in mcp::server::tool_names() {
        assert!(
            reply.body.contains(name),
            "the remote surface must list {name}: {}",
            reply.body
        );
    }
}

#[test]
fn a_write_through_mcp_persists_in_the_durable_object() {
    let person = account("mcpwrite");
    let created = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "MCP write" }))
        .send();
    let id = created.json()["id"].as_str().expect("an id").to_owned();

    let call = |body: serde_json::Value| {
        Call::post(API, format!("/files/{id}/mcp"))
            .bearer(&person.token)
            .json(&body)
            .send()
    };

    let before = call(json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "get_document", "arguments": {} }
    }));
    assert_eq!(before.status, 200, "{}", before.body);

    let wrote = call(json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "create_frame", "arguments": {
            "parent": 0, "properties": { "data-name": "From a test" }, "dryRun": false
        }}
    }));
    assert_eq!(wrote.status, 200, "{}", wrote.body);
    assert!(!wrote.body.contains("\"isError\":true"), "{}", wrote.body);

    // **The point of the test.** A second request is a second entry into the
    // object; if the op log did not persist, the frame would be gone.
    let after = call(json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": { "name": "get_document", "arguments": {} }
    }));
    assert_eq!(after.status, 200, "{}", after.body);
    assert!(
        after.body.contains("From a test"),
        "the write must survive into the next request: {}",
        after.body
    );
    assert!(
        !before.body.contains("From a test"),
        "and must not have been there before it"
    );
}

#[test]
fn a_dry_run_through_the_remote_transport_changes_nothing() {
    let person = account("mcpdry");
    let created = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "MCP dry run" }))
        .send();
    let id = created.json()["id"].as_str().expect("an id").to_owned();

    let call = |body: serde_json::Value| {
        Call::post(API, format!("/files/{id}/mcp"))
            .bearer(&person.token)
            .json(&body)
            .send()
    };

    let dry = call(json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "create_frame", "arguments": {
            "parent": 0, "properties": { "data-name": "Never real" }, "dryRun": true
        }}
    }));
    assert_eq!(dry.status, 200, "{}", dry.body);

    let doc = call(json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "get_document", "arguments": {} }
    }));
    assert!(
        !doc.body.contains("Never real"),
        "a dry run must stage nothing, even remotely: {}",
        doc.body
    );
}

#[test]
fn an_mcp_call_against_somebody_elses_file_is_refused() {
    let owner = account("mcpowner");
    let stranger = account("mcpstranger");
    let created = Call::post(API, "/files")
        .bearer(&owner.token)
        .json(&json!({ "name": "Not yours" }))
        .send();
    let id = created.json()["id"].as_str().expect("an id").to_owned();

    let reply = Call::post(API, format!("/files/{id}/mcp"))
        .bearer(&stranger.token)
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .send();
    assert_eq!(reply.status, 404, "{}", reply.body);
}

// --- the session a browser actually holds -----------------------------------

#[test]
fn a_second_token_for_the_same_session_identifies_the_same_person() {
    // Tokens are 15 minutes (D-045), so a browser exchanges repeatedly. Each
    // one must name the same subject.
    //
    // Deliberately *not* asserted: that the second token differs from the
    // first. Two exchanges inside the same second carry identical claims, so
    // they sign to identical bytes — an earlier version of this test asserted
    // they differed and failed, which was the test being wrong about JWTs
    // rather than the issuer being wrong about anything.
    let person = account("refresh");
    let again = token_for(&person.cookie);

    let reply = Call::get(API, "/me").bearer(&again).send();
    assert_eq!(reply.status, 200, "{}", reply.body);
    assert_eq!(reply.json()["user"], person.user_id);
}

/// The regression test for the module-global pool.
///
/// `apps/auth` cached a `pg.Pool` per isolate, so the second request was handed
/// a socket opened during the first and the runtime killed it. Three identical
/// sign-ups returned 200, 500, 200. **Sequential on purpose** — the bug is
/// about reuse across requests, not about load, and a parallel version would
/// pass for the wrong reason the moment each request got a fresh isolate.
#[test]
fn consecutive_requests_each_get_a_usable_database_connection() {
    for i in 0..5 {
        let person = account(&format!("sequential{i}"));
        let reply = Call::get(API, "/me").bearer(&person.token).send();
        assert_eq!(
            reply.status, 200,
            "request {i} failed — a connection is being reused across requests: {}",
            reply.body
        );
    }
}

/// The regression test for the personal-workspace slug race.
///
/// `uniqueSlug` asked whether a slug was free and the insert then took it; two
/// sign-ups in that gap both read it as free. Ten at once produced one success
/// and nine `organization_slug_key` violations. **Parallel on purpose**, and
/// every account shares a display name so they contend for one slug.
#[test]
fn simultaneous_signups_with_the_same_name_all_get_a_workspace() {
    let handles: Vec<_> = (0..8)
        .map(|i| std::thread::spawn(move || account(&format!("race{i}"))))
        .collect();

    for (i, handle) in handles.into_iter().enumerate() {
        let person = handle
            .join()
            .unwrap_or_else(|_| panic!("sign-up {i} panicked"));
        let reply = Call::get(API, "/me").bearer(&person.token).send();
        assert_eq!(reply.status, 200, "{}", reply.body);
        assert_eq!(reply.json()["user"], person.user_id);
    }
}

#[test]
fn the_auth_worker_is_reachable_on_its_own_port_too() {
    // Both Workers run in `just dev-up`; `apps/api` reaches auth over the
    // service binding, and the tests reach it directly to mint tokens. If this
    // fails the rest of the suite is testing nothing.
    let reply = Call::get(AUTH, "/health").send();
    assert_eq!(reply.status, 200, "{}", reply.body);
}

// --- the landing: POST /start (D-086) ---------------------------------------

#[test]
fn a_new_account_lands_in_a_file_that_was_made_for_it() {
    // The whole of D-086 in one request: a person who has just signed up has
    // no workspace content at all, and what they should see next is a canvas.
    let person = account("landing");

    let started = Call::post(API, "/start").bearer(&person.token).send();
    assert_eq!(started.status, 201, "{}", started.body);
    let body = started.json();

    assert_eq!(body["created"], json!(true));
    assert_eq!(body["project"]["name"], json!("Drafts"));
    // The file is *in* the project, not loose beside it.
    assert_eq!(body["file"]["folderId"], body["project"]["id"]);

    let name = body["file"]["name"].as_str().expect("a name");
    assert_ne!(
        name, "Untitled",
        "a file nobody can tell apart from the next"
    );
    assert_eq!(
        name.split(' ').count(),
        2,
        "expected a two-word name, got {name}"
    );

    // And it is a real row: readable by id, through Hyperdrive, afterwards.
    let id = body["file"]["id"].as_str().expect("an id");
    let fetched = Call::get(API, format!("/files/{id}"))
        .bearer(&person.token)
        .send();
    assert_eq!(fetched.status, 200, "{}", fetched.body);
    assert_eq!(fetched.json()["name"], json!(name));
}

#[test]
fn starting_a_second_time_opens_the_same_file_rather_than_making_another() {
    // Every launch calls this. A landing that created a file each time would
    // give somebody who opens the app twice a day two hundred files a year.
    let person = account("landing-twice");

    let first = Call::post(API, "/start").bearer(&person.token).send();
    assert_eq!(first.status, 201, "{}", first.body);
    let second = Call::post(API, "/start").bearer(&person.token).send();
    assert_eq!(second.status, 200, "{}", second.body);

    assert_eq!(second.json()["created"], json!(false));
    assert_eq!(second.json()["file"]["id"], first.json()["file"]["id"]);

    let listed = Call::get(API, "/files").bearer(&person.token).send();
    assert_eq!(
        listed.json()["files"].as_array().expect("files").len(),
        1,
        "the landing made a second file: {}",
        listed.body
    );
}

#[test]
fn one_persons_landing_is_never_another_persons_file() {
    let alice = account("landing-alice");
    let bob = account("landing-bob");

    let hers = Call::post(API, "/start").bearer(&alice.token).send();
    let his = Call::post(API, "/start").bearer(&bob.token).send();
    assert_ne!(hers.json()["file"]["id"], his.json()["file"]["id"]);
    assert_eq!(his.json()["created"], json!(true), "{}", his.body);

    // Bob's token must not reach the file the landing made for Alice.
    let id = hers.json()["file"]["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    let peek = Call::get(API, format!("/files/{id}"))
        .bearer(&bob.token)
        .send();
    assert_eq!(peek.status, 404, "{}", peek.body);
}

#[test]
fn a_file_created_without_a_name_is_given_one() {
    // The same vocabulary the landing uses, because it is the same code path:
    // an agent creating a file over MCP gets a name a person can find again.
    let person = account("unnamed");
    let created = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({}))
        .send();
    assert_eq!(created.status, 201, "{}", created.body);

    let name = created.json()["name"].as_str().expect("a name").to_owned();
    assert_ne!(name, "Untitled");
    assert_eq!(name.split(' ').count(), 2, "got {name}");
}

#[test]
fn me_carries_the_names_behind_the_ids() {
    // The service binding again, and a second route over it: the rail cannot
    // say "Puru's workspace" from a token, because a token carries ids only.
    let person = account("named");
    let body = Call::get(API, "/me").bearer(&person.token).send().json();

    assert_eq!(body["name"], json!("Test Person"));
    assert_eq!(body["email"], json!(person.email));

    // **And no workspace name, correctly.** A browser token minted from a
    // session carries no `org` claim, so this caller is acting personally —
    // `workspace` is null and naming one would be an invention. The desktop's
    // OAuth token does carry `org` (`grant.ts`), which is the path the
    // dashboard rail draws a workspace name on; `apps/auth`'s identity suite
    // covers the lookup itself against real Postgres.
    assert_eq!(body["workspace"], json!(null), "{body}");
    assert_eq!(body["workspaceName"], json!(null));
}

// --- the desktop's socket, against the real Durable Object (D-086) ----------

/// The whole of what the landing screen needs, end to end.
///
/// `POST /start` for the file, then **the desktop's own transport** — the same
/// `sync::NativeSocket` and `client::Live` the app runs — against the deployed
/// route, a real token and a real Durable Object. Then it opens a *second*
/// connection and reads the document back.
///
/// **The reconnect is the point.** A document that holds an edit for as long
/// as the editor stays open is not a document that was saved; the second
/// connection is the closest a test gets to quitting the app and launching it
/// again, which is what D-079 asks a screen to prove.
#[test]
fn an_edit_from_the_desktops_own_transport_survives_a_reconnect() {
    use client::{Command, Editor, Live, Place, ROOT, tree};
    use std::time::{Duration, Instant};
    use sync::{LOCAL_ACTOR, NativeSocket, Status, Transport};

    /// Pump the link until `done`, or give up. The editor's frame does this;
    /// a test has no frame, so it does it by hand.
    fn until(
        live: &mut Live<NativeSocket>,
        what: &str,
        mut done: impl FnMut(&mut Live<NativeSocket>) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut now = 0.0;
        while Instant::now() < deadline {
            now += 0.033;
            live.tick(now);
            if done(live) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("timed out waiting for {what}");
    }

    fn open(url: &str, token: &str) -> Live<NativeSocket> {
        let mut live = Live::new(
            Editor::new(LOCAL_ACTOR),
            NativeSocket::connect(url, Some(token)),
            url,
        );
        until(&mut live, "the socket to open", |l| {
            l.transport_mut().is_open()
        });
        live
    }

    let person = account("socket");
    let started = Call::post(API, "/start").bearer(&person.token).send();
    assert_eq!(started.status, 201, "{}", started.body);
    let file = started.json()["file"]["id"]
        .as_str()
        .expect("a file id")
        .to_owned();

    // `ws://`, because the local stack is http. The desktop derives this from
    // its API base rather than from a second variable.
    let url = format!("ws://localhost:8788/files/{file}/document");

    let mut first = open(&url, &person.token);
    assert!(
        first.edit(Command::Insert {
            parent: ROOT,
            place: Place::Last,
            props: vec![(tree::NAME.to_string(), "Landing proof".to_string())],
        }),
        "the editor refused an insert into an empty document"
    );
    // Synced means the room has acknowledged it, not that we sent it.
    until(&mut first, "the room to acknowledge the edit", |l| {
        l.status() == Status::Synced
    });
    drop(first);

    // A second connection, as a relaunched app would make.
    let mut again = open(&url, &person.token);
    until(&mut again, "the document to arrive", |l| {
        tree::rows(&l.editor)
            .iter()
            .any(|r| r.label == "Landing proof")
    });

    assert!(
        tree::rows(&again.editor)
            .iter()
            .any(|r| r.label == "Landing proof"),
        "the Durable Object did not keep the edit"
    );
}

// --- what the dashboard does to a file and a project (D-088) ----------------
//
// Every one of these returned 500 in production while this suite was green,
// because a Hyperdrive connection serves exactly one query and each route read
// a row before writing it (D-090). The local stack has no Hyperdrive, so these
// tests cannot reproduce *that* — `cargo xtask check` guards it instead. What
// they do cover is the half a guard cannot: that each route does the right
// thing to the right rows, and refuses somebody else's.

#[test]
fn a_file_can_be_renamed_and_keeps_its_document() {
    let person = account("rename-file");
    let made = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "Before" }))
        .send();
    let id = made.json()["id"].as_str().expect("an id").to_owned();
    let document = made.json()["documentId"].clone();

    let renamed = Call::patch(API, format!("/files/{id}"))
        .bearer(&person.token)
        .json(&json!({ "name": "After" }))
        .send();
    assert_eq!(renamed.status, 200, "{}", renamed.body);
    assert_eq!(renamed.json()["name"], json!("After"));
    // **The document id must not move.** It names the Durable Object; a rename
    // that changed it would strand every edit already in the file.
    assert_eq!(renamed.json()["documentId"], document);
}

#[test]
fn a_nameless_rename_is_refused_rather_than_stored() {
    let person = account("rename-empty");
    let made = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "Keeps its name" }))
        .send();
    let id = made.json()["id"].as_str().expect("an id").to_owned();

    for body in [json!({}), json!({ "name": "" }), json!({ "name": "   " })] {
        let refused = Call::patch(API, format!("/files/{id}"))
            .bearer(&person.token)
            .json(&body)
            .send();
        assert_eq!(refused.status, 400, "{}", refused.body);
    }

    let still = Call::get(API, format!("/files/{id}"))
        .bearer(&person.token)
        .send();
    assert_eq!(still.json()["name"], json!("Keeps its name"));
}

#[test]
fn a_file_moves_between_projects_and_back_out_of_all_of_them() {
    let person = account("move-file");
    let project = Call::post(API, "/folders")
        .bearer(&person.token)
        .json(&json!({ "name": "Product" }))
        .send();
    let project_id = project.json()["id"].as_str().expect("an id").to_owned();

    let made = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "Wanderer" }))
        .send();
    let id = made.json()["id"].as_str().expect("an id").to_owned();
    assert_eq!(made.json()["folderId"], json!(null), "loose to begin with");

    let moved = Call::post(API, format!("/files/{id}/move"))
        .bearer(&person.token)
        .json(&json!({ "folderId": project_id }))
        .send();
    assert_eq!(moved.status, 200, "{}", moved.body);
    assert_eq!(moved.json()["folderId"], json!(project_id));

    // Out of every project is a real destination, not a missing argument.
    let out = Call::post(API, format!("/files/{id}/move"))
        .bearer(&person.token)
        .json(&json!({ "folderId": null }))
        .send();
    assert_eq!(out.status, 200, "{}", out.body);
    assert_eq!(out.json()["folderId"], json!(null));
}

#[test]
fn deleting_a_file_puts_it_in_the_archive_and_restoring_brings_it_back() {
    let person = account("archive-file");
    let made = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "Second thoughts" }))
        .send();
    let id = made.json()["id"].as_str().expect("an id").to_owned();

    let deleted = Call::delete(API, format!("/files/{id}"))
        .bearer(&person.token)
        .send();
    assert_eq!(deleted.status, 200, "{}", deleted.body);

    // Gone from the list, present in the trash — the two must agree.
    let listed = Call::get(API, "/files").bearer(&person.token).send();
    assert!(
        !listed.body.contains("Second thoughts"),
        "a deleted file is still in /files: {}",
        listed.body
    );
    let archived = Call::get(API, "/archive").bearer(&person.token).send();
    assert_eq!(archived.status, 200, "{}", archived.body);
    assert!(
        archived.body.contains("Second thoughts"),
        "{}",
        archived.body
    );

    let restored = Call::post(API, format!("/files/{id}/restore"))
        .bearer(&person.token)
        .send();
    assert_eq!(restored.status, 200, "{}", restored.body);
    let back = Call::get(API, "/files").bearer(&person.token).send();
    assert!(back.body.contains("Second thoughts"), "{}", back.body);
}

#[test]
fn search_matches_part_of_a_name_and_ignores_the_rest() {
    let person = account("search");
    for name in ["Inventive quartz", "Unique zenith", "Checkout flow"] {
        Call::post(API, "/files")
            .bearer(&person.token)
            .json(&json!({ "name": name }))
            .send();
    }

    let found = Call::get(API, "/files?q=quar").bearer(&person.token).send();
    assert_eq!(found.status, 200, "{}", found.body);
    let files = found.json()["files"].as_array().expect("files").clone();
    assert_eq!(files.len(), 1, "{}", found.body);
    assert_eq!(files[0]["name"], json!("Inventive quartz"));

    // A wildcard in the term is a character, not a wildcard.
    let literal = Call::get(API, "/files?q=%25").bearer(&person.token).send();
    assert_eq!(
        literal.json()["files"].as_array().expect("files").len(),
        0,
        "`%` matched everything: {}",
        literal.body
    );
}

#[test]
fn deleting_a_project_keeps_the_files_that_were_in_it() {
    // The surprising half, and the reason it is one statement: a person
    // tidying their sidebar has not asked to lose the work inside it.
    let person = account("delete-project");
    let project = Call::post(API, "/folders")
        .bearer(&person.token)
        .json(&json!({ "name": "Spring campaign" }))
        .send();
    let project_id = project.json()["id"].as_str().expect("an id").to_owned();

    let made = Call::post(API, "/files")
        .bearer(&person.token)
        .json(&json!({ "name": "Survivor", "folderId": project_id }))
        .send();
    assert_eq!(made.status, 201, "{}", made.body);
    let file_id = made.json()["id"].as_str().expect("an id").to_owned();

    let deleted = Call::delete(API, format!("/folders/{project_id}"))
        .bearer(&person.token)
        .send();
    assert_eq!(deleted.status, 200, "{}", deleted.body);
    assert_eq!(deleted.json()["filesKept"], json!(true));

    let file = Call::get(API, format!("/files/{file_id}"))
        .bearer(&person.token)
        .send();
    assert_eq!(file.status, 200, "the file was destroyed with its project");
    assert_eq!(file.json()["folderId"], json!(null), "it should be unfiled");

    let projects = Call::get(API, "/folders").bearer(&person.token).send();
    assert!(
        !projects.body.contains("Spring campaign"),
        "the project is still listed: {}",
        projects.body
    );
}

#[test]
fn a_project_can_be_renamed() {
    let person = account("rename-project");
    let project = Call::post(API, "/folders")
        .bearer(&person.token)
        .json(&json!({ "name": "Untitled folder" }))
        .send();
    let id = project.json()["id"].as_str().expect("an id").to_owned();

    let renamed = Call::patch(API, format!("/folders/{id}"))
        .bearer(&person.token)
        .json(&json!({ "name": "Marketing" }))
        .send();
    assert_eq!(renamed.status, 200, "{}", renamed.body);
    assert_eq!(renamed.json()["name"], json!("Marketing"));
}

#[test]
fn none_of_it_reaches_somebody_else_s_workspace() {
    // The assertion that matters most. Every route above re-checks ownership,
    // and a 404 rather than a 403 is deliberate: telling an unauthorized
    // caller that a file *exists* turns an id guess into a confirmation.
    let alice = account("owner-alice");
    let bob = account("stranger-bob");

    let hers = Call::post(API, "/files")
        .bearer(&alice.token)
        .json(&json!({ "name": "Hers alone" }))
        .send();
    let file = hers.json()["id"].as_str().expect("an id").to_owned();
    let project = Call::post(API, "/folders")
        .bearer(&alice.token)
        .json(&json!({ "name": "Hers too" }))
        .send();
    let project = project.json()["id"].as_str().expect("an id").to_owned();

    let attempts = [
        Call::patch(API, format!("/files/{file}"))
            .bearer(&bob.token)
            .json(&json!({ "name": "Mine now" })),
        Call::post(API, format!("/files/{file}/move"))
            .bearer(&bob.token)
            .json(&json!({ "folderId": null })),
        Call::delete(API, format!("/files/{file}")).bearer(&bob.token),
        Call::post(API, format!("/files/{file}/restore")).bearer(&bob.token),
        Call::patch(API, format!("/folders/{project}"))
            .bearer(&bob.token)
            .json(&json!({ "name": "Mine now" })),
        Call::delete(API, format!("/folders/{project}")).bearer(&bob.token),
    ];
    for attempt in attempts {
        let refused = attempt.send();
        assert_eq!(
            refused.status, 404,
            "a stranger got through: {}",
            refused.body
        );
    }

    // And nothing moved.
    let still = Call::get(API, format!("/files/{file}"))
        .bearer(&alice.token)
        .send();
    assert_eq!(still.json()["name"], json!("Hers alone"));
}
