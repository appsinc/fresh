# apps/api

The Rust Worker. Documents, Durable Objects, MCP tools, Artifacts.

## Why this is Rust and not Hono

`0009-mcp-surface.md` requires one identical MCP tool surface across local and remote.
Local MCP is Rust inside `apps/desktop`. If this were TypeScript, the JSX parser, the CRDT
ops and roughly forty tools would exist **twice** — in the two places where a divergence is
a silent correctness bug, an agent script behaving differently in CI than on a laptop.

The Durable Object compounds it: the live CRDT lives in DO storage, so the DO itself runs
merge logic that is [`crates/crdt`](../../crates/crdt/).

This app has two planes. The **document plane** — MCP, CRDT, DO, parse/serialise, the
tree-aware merge driver — has no choice. The **control plane** (CRUD on metadata) does, and
stays here so `file` the row and `file` the document are not owned by two services in two
languages (D-027).

## Rules

- **Verifies tokens, never issues them.** `apps/auth` issues. Prefer org and role claims
  inside the token so verification is local and an MCP tool call costs no round trip.
- Owns `file`, `folder`, `share_link`, `comment`, `usage`. Reads auth's membership tables
  **read-only**. Never writes a table `apps/auth` owns (D-027).
- Postgres through the **Hyperdrive** binding — one connection per request, since Workers
  cannot hold long-lived TCP.
- Calls `apps/auth` over a **service binding** (D-031).
- Is the MCP **protected resource**: advertises the authorization server at
  `/.well-known/oauth-protected-resource`.

## Verified before committing to this

`workers-rs` supports Hyperdrive with `tokio-postgres`, with an example in Cloudflare's own
repository. **Durable Objects in Rust is the one unverified assumption** —
`docs/todos/02-up-next/0014-rust-durable-objects-spike.md` clears it before production code.
