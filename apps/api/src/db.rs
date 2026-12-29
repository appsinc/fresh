//! Postgres from a Worker, through Hyperdrive (D-029).
//!
//! There is no TCP stack on wasm32, which is why `Hyperdrive::connect` hands
//! us a socket rather than us opening one. `worker::Socket` implements tokio's
//! `AsyncRead` and `AsyncWrite`, so `tokio_postgres::Config::connect_raw`
//! takes it directly — no runtime, no TLS stack, nothing that needs a thread.
//!
//! # The connection is scoped, and that is the whole point (D-091)
//!
//! The first version spawned the connection task with `spawn_local` and handed
//! back a `Client`. The task outlived the query, the request ended, and the
//! connection was dropped **mid-conversation** — before `tokio_postgres` had
//! flushed its `Terminate` and before the server had finished answering.
//!
//! Hyperdrive pools the server side. A connection abandoned in that state goes
//! back into the pool with bytes still on it, and the next request to borrow it
//! reads them as the answer to a question it never asked:
//!
//! ```text
//! (error) store: unexpected message from server
//! ```
//!
//! Measured against production: **12 failures in 30** on a single route, and
//! the failures land on *other people's* requests, which is why it reads as
//! random rather than as a bug in whatever was running.
//!
//! So [`with`] owns the connection for exactly as long as the query, and then
//! drives it to completion before returning. The socket is quiesced when it
//! goes back to the pool, every time, because there is no path out of this
//! function that skips it.
//!
//! # Draining was only half of it (D-091)
//!
//! The other half is not here: a pooled *session* keeps the prepared
//! statements the last borrower left on it, so a fresh isolate asks Postgres
//! for a name it already has. Draining the connection is what lets
//! `tokio_postgres` send its `Close` for the statement at all — but the
//! statements an **earlier, undrained** deploy left behind outlive any fix on
//! this side, and a reused session was measured still carrying
//! `prepared=[s1,s2,s0]` hours later. So `crates/store` names no statement in
//! the first place; `crates/store/src/sql.rs` is where that is argued, and
//! `cargo xtask check` is what holds it.

use futures_util::future::{Either, select};
use tokio_postgres::{Client, NoTls};
use worker::{Env, Error, Result};

/// Run one query on a connection that is closed cleanly afterwards.
///
/// The body takes the `Client` **by value** and drops it when it finishes,
/// which is what tells `tokio_postgres` to terminate. This function then waits
/// for that termination to reach the socket.
///
/// # Errors
/// When the binding is missing, Postgres refuses the handshake, or the
/// connection ends before the query does.
pub(crate) async fn with<F, Fut, T>(env: &Env, body: F) -> Result<T>
where
    F: FnOnce(Client) -> Fut,
    Fut: Future<Output = T>,
{
    let hyperdrive = env.hyperdrive("FRESH_DB")?;
    let socket = hyperdrive.connect()?;

    let mut config = tokio_postgres::Config::new();
    config
        .user(hyperdrive.user())
        .password(hyperdrive.password())
        .dbname(hyperdrive.database());

    let (client, connection) = config
        .connect_raw(socket, NoTls)
        .await
        .map_err(|e| Error::RustError(format!("postgres: {e}")))?;

    // The connection drives the protocol; the body drives the query. Both have
    // to be polled, and neither may outlive this call.
    let mut connection = Box::pin(connection);
    let running = Box::pin(body(client));

    let answer = match select(running, connection).await {
        Either::Left((answer, rest)) => {
            connection = rest;
            answer
        }
        // The socket died first. There is no answer to return and nothing to
        // quiesce — reporting it is all that is left.
        Either::Right((ended, _)) => {
            let reason = ended.err().map_or_else(
                || "the connection closed before the query finished".to_owned(),
                |e| e.to_string(),
            );
            return Err(Error::RustError(format!("postgres: {reason}")));
        }
    };

    // **The line this module exists for.** `body` has dropped the client, so
    // this resolves as soon as the terminate is flushed — leaving the socket
    // clean for whoever Hyperdrive lends it to next.
    if let Err(e) = connection.as_mut().await {
        worker::console_error!("postgres connection closed: {e}");
    }
    Ok(answer)
}
