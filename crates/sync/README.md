# crates/sync

The **client half** of collaboration: the local op log, the WebSocket transport to a
document's Durable Object, the offline queue, and reconnect.

## Contract

- Native and browser wasm. **Not used server-side** — the Durable Object uses
  [`crdt`](../crdt/) directly rather than going through this.
- Offline is normal operation, not an error state. Mutations queue locally and merge on
  reconnect (D-53's design says so in words; this crate makes it true).
- Edits from the GUI, from local MCP and from remote MCP all go through the same op log.
  There is no privileged path.

## Depends on

[`crdt`](../crdt/) for the ops and merge, and [`docwire`](../docwire/) for the encoding.
This crate owns transport and durability, not semantics.

## What exists

- `transport.rs` — the `Transport` seam, plus `Loopback` so the offline tests never open a
  socket. The same client drives a browser WebSocket and a desktop socket, which is what
  stops the two shells forking.
- `socket.rs` — a real `Transport` over a browser `WebSocket`. Browser-only: there is no
  `WebSocket` on a native host and this crate does not own one.
- `client.rs` — the local document, the outbound queue, connect/reconnect, and the four
  states D-53 designs: offline, syncing, synced, conflict.
- `link.rs` — **the same queue with the document taken out.** `SyncClient` owns a
  `Document` because a headless client has nothing else to own one; an *editor* already has
  one, with selection, history and command validation attached, and two documents in one
  app is a divergence a user finds for you. `apps/web` edits through `Link`.
- `room.rs` — the room contract as a pure state machine, with the I/O taken out.
- `presence.rs` — who else is in the file, and where their pointer is.

## Presence is the opposite of everything else here

The op queue exists so that an edit is never lost. A cursor position is worthless three
seconds after it was true, so **losing one is a non-event and keeping one is the bug**.
Three consequences, each of which is a test:

- `Link::announce` is **never queued**. Offline it drops the message and returns `false`,
  and a failed announcement is not a `Conflict` — the next one is 50ms away and carries
  strictly fresher information
- `Room` **never writes presence to the log**. Five hundred pointer moves leave the log
  empty, and a log with presence interleaved is byte for byte the log without it
- a peer who stops talking expires after ten seconds, because a tab closed by the operating
  system never says goodbye. The explicit leave exists anyway — waiting out an expiry is the
  difference between a tool that feels alive and one that feels laggy

`Reply::Others` — everyone except the sender — exists for this. An editor draws every cursor
it is told about, so its own coming back would be a second cursor chasing the real one, and
unlike an op there is nothing to acknowledge to pay for the echo with.

**Colour is derived, never negotiated.** A peer's palette slot is a pure function of the
actor the room assigned, so two editors agree about who is orange without spending a message
on it. This crate owns the mapping and not the palette: it has no business knowing what a
colour is.

## Why a room lives in the client crate

Three things need to agree about what a room does: the development server
(`examples/room.rs`), the socket integration test (`tests/socket.rs`), and the editor's own
tests in `apps/web`. Each was holding its own transcription of one contract, free to drift.
`room.rs` is that contract stated once — messages in, messages out, no socket, no runtime,
no `tokio`.

**It is not the Durable Object**, and must never be read as proof that the deployed path
works. The deployed path is `GET /files/:id/document`, which authenticates through
`apps/auth` and reads a file row from Postgres — a stack that has never run against real
infrastructure (`0028-auth-deployment`) and which `apps/api` owns.

## Why `flush` tracks what it already sent

The editor calls `flush` on every frame. Without a sent-watermark it re-sends the entire
queue each time, so an op waiting on a round trip goes out thirty times a second and the
room's log grows by thirty copies of it. **The document still converges** — which is
exactly why this was worth a test rather than a comment.

## `tokio` is a dev-dependency, never a dependency

`examples/room.rs` and `tests/socket.rs` need a runtime; nothing that ships does. Those
declarations are inline in `Cargo.toml` rather than in `[workspace.dependencies]` on
purpose: that table is the one file every track writes and `paths.md` names it as the known
collision point.

## What a real socket proves, and what it does not

`tests/socket.rs` puts a TCP listener, a WebSocket handshake, JSON framing and two separate
connections between two `Link`s, and asserts they converge. What it cannot cover is
`socket.rs` itself — `web_sys` does not run natively, so **two browser tabs are that
transport's only proof**, and `just room` plus `just web-live` is how they are run.

## Actor 0 is ours (D-062)

The room assigns an actor per connection and **never tells the client what it is** — there
is no `docwire` message for it, and the actor on a client's op is discarded. So a locally
applied op cannot carry its real actor.

`DocRoom::assign_actor` hands out actors from **1**, so the client applies optimistically as
**0**, which the CRDT's `(lamport, actor)` tie-break makes strictly weaker than any server
actor. The echo therefore supersedes the optimistic op deterministically rather than racing
it.

**The cost, stated:** between the local edit and the echo, a concurrent op at the same
Lamport from another actor beats ours and the screen is briefly wrong. It corrects itself.
Waiting for the server before showing a user their own typing would be worse.
