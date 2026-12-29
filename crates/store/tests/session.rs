//! The pooled session that cost production a fifth of its requests (D-091).
//!
//! `tokio_postgres` names prepared statements from a process-global counter,
//! so a fresh isolate starts again at `s0` and is handed a pooled session that
//! already has `s0` on it. The whole of [`store`] therefore binds parameters
//! to the **unnamed** statement instead, and these tests are what hold it
//! there: both of them plant exactly what production was measured carrying —
//! `prepared=[s1,s2,s0]` — and then ask the crate to work anyway.

mod support;

use store::Owner;
use support::TestDb;

/// How many of `s0`, `s1`, `s2`, … the previous borrower is pretending to
/// have left behind.
///
/// Production was measured carrying three. This plants far more on purpose:
/// `tokio_postgres` keeps its counter **per process**, and a test binary that
/// has prepared a few statements of its own is already past `s2`. Planting
/// well beyond anything one test process reaches is what makes the collision
/// certain rather than dependent on which test ran first.
const LEFTOVERS: u32 = 256;

/// What a session reused from Hyperdrive's pool actually looks like.
async fn plant_the_pools_leftovers(db: &TestDb) {
    let sql: String = (0..LEFTOVERS)
        .map(|n| format!("PREPARE s{n} AS SELECT 1;"))
        .collect();
    db.client
        .simple_query(&sql)
        .await
        .expect("plant the previous borrower's statements");
}

/// How many statements the session is carrying.
async fn prepared_count(db: &TestDb) -> i64 {
    db.client
        .query_typed_one("SELECT count(*) FROM pg_prepared_statements", &[])
        .await
        .expect("read pg_prepared_statements")
        .get(0)
}

/// **The regression.** Every store call still works on a session somebody
/// else prepared `s0` through `s2` on.
///
/// Before the fix this failed on the *first* call and succeeded on the
/// second, which is exactly why it read as random in production rather than as
/// a bug in any one route.
///
/// Both tests plant the leftovers on the same session the calls then use,
/// because that is what the pool does: the session outlives the borrower.
#[tokio::test]
async fn a_session_full_of_someone_elses_statements_still_serves_every_call() {
    let db = TestDb::new("session_reuse").await;
    let (org, user) = db.seed_workspace().await;
    let owner = Owner::Workspace(org);

    plant_the_pools_leftovers(&db).await;

    let folder = store::create_folder(&db.client, "fold_s1", &owner, "Project", None)
        .await
        .expect("create a folder on a reused session");
    let file = store::create_file(
        &db.client,
        "file_s1",
        "doc_s1",
        &owner,
        &user,
        "Reused session",
        Some(&folder.id),
    )
    .await
    .expect("create a file on a reused session");

    store::get_file(&db.client, &file.id).await.expect("read");
    store::list_files(&db.client, &owner, None)
        .await
        .expect("list");
    store::search_files(&db.client, &owner, "Reused")
        .await
        .expect("search");
    store::rename_file(&db.client, &file.id, &owner, "Renamed")
        .await
        .expect("rename");
    store::delete_file(&db.client, &file.id, &owner)
        .await
        .expect("delete");
    store::restore_file(&db.client, &file.id, &owner)
        .await
        .expect("restore");
    store::list_folders(&db.client, &owner, None)
        .await
        .expect("list folders");

    db.drop().await;
}

/// **And the crate leaves no name of its own behind**, which is the property
/// the fix rests on rather than a side effect of it.
///
/// Without this, the first `client.query` anyone reintroduces passes every
/// other test in the suite — a single connection never collides with itself —
/// and fails only once a pool is in front of it, in production, on somebody
/// else's request.
#[tokio::test]
async fn the_crate_prepares_nothing_that_outlives_the_query() {
    let db = TestDb::new("session_names").await;
    let (org, user) = db.seed_workspace().await;
    let owner = Owner::Workspace(org);

    plant_the_pools_leftovers(&db).await;

    store::create_file(
        &db.client,
        "file_s2",
        "doc_s2",
        &owner,
        &user,
        "No names please",
        None,
    )
    .await
    .expect("create");
    store::list_files(&db.client, &owner, None)
        .await
        .expect("list");

    assert_eq!(
        prepared_count(&db).await,
        i64::from(LEFTOVERS),
        "store left a named statement on the session; it must bind to the unnamed one"
    );

    db.drop().await;
}
