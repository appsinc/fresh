//! Postgres from a Worker, through Hyperdrive (D-029).
//!
//! There is no TCP stack on wasm32, which is why `Hyperdrive::connect` hands
//! us a socket rather than us opening one. `worker::Socket` implements tokio's
//! `AsyncRead` and `AsyncWrite`, so `tokio_postgres::Config::connect_raw`
//! takes it directly — no runtime, no TLS stack, nothing that needs a thread.
//!
//! A connection per request, deliberately. Hyperdrive pools on its side, which
//! is the whole reason it exists; holding one open across requests in an
//! isolate that may be evicted at any moment buys little and leaks when it
//! goes wrong.

use tokio_postgres::{Client, NoTls};
use worker::{Env, Error, Result};

/// Connect, and spawn the connection task the client talks through.
///
/// # Errors
/// When the binding is missing or Postgres refuses the handshake.
pub(crate) async fn connect(env: &Env) -> Result<Client> {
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

    // The connection drives the protocol and resolves when the socket closes.
    // Without this nothing moves: the client only queues.
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(e) = connection.await {
            worker::console_error!("postgres connection closed: {e}");
        }
    });

    Ok(client)
}
