# crates/mcp

**The tool surface. Defined once.**

`apps/desktop` serves it locally over stdio and localhost HTTP against the in-memory
document. `apps/api` serves it remotely against the document's Durable Object. Same crate.

## Contract

- Compiles to **native, browser wasm and Workers wasm**.
- **Platform-agnostic**, and it does not know whether it is local or remote. Transport and
  authorization live in the apps; tool names, parameters and semantics live here.
- **Expose intent, not primitives** (`docs/specs/0009-mcp-surface.md`). A surface of
  `create_rect(x, y, w, h, fill)` produces garbage, because an agent composing a UI from
  rectangles has no notion of structure, rhythm or system.
- Never a privileged path around the CRDT.

## Why this crate exists at all

D-020 requires that an agent script written against local MCP runs unchanged against
remote. One crate is how that becomes a compile-time fact instead of a promise kept by
discipline.
