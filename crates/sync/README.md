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

[`crdt`](../crdt/) for the ops and merge. This crate owns transport and durability, not
semantics.
