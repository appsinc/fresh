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
- `client.rs` — the local document, the outbound queue, connect/reconnect, and the four
  states D-53 designs: offline, syncing, synced, conflict.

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
