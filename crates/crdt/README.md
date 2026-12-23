# crates/crdt

The runtime document model: a node tree with **stable IDs**, the op set, and merge.

## Contract

- Compiles to **native, browser wasm and Workers wasm**. `apps/api`'s Durable Object runs
  this crate's merge logic directly.
- **Platform-agnostic.** No filesystem, no `tokio`, no transport, no storage knowledge.
- **CRDT the tree, not the text** (D-010). JSX source is what we write at commit time; the
  runtime model is this.
- **Fractional indexing for child order from day one.** Retrofitting ordering is a rewrite.
- MCP is never a privileged path around this. An agent mutation is an op like any other
  (D-020).

## Blocked on

`docs/todos/02-up-next/0008-crdt-choice.md` — custom LWW-per-property with fractional
indexing versus an off-the-shelf CRDT. The leaning is custom, because a design document has
a constrained op set that does not need a general CRDT. **Prototype before committing;
retrofitting is a rewrite.**
