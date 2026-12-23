# crates/

Where the product actually lives. `../apps/` are thin shells over these.

| Crate | Does | Targets |
|---|---|---|
| [`doc`](doc/) | JSX + Tailwind subset — parse, validate, serialise | native · browser · Workers |
| [`crdt`](crdt/) | node tree, stable IDs, ops, fractional indexing | native · browser · Workers |
| [`mcp`](mcp/) | the tool surface, defined once | native · browser · Workers |
| [`sync`](sync/) | client half of collaboration | native · browser |
| [`canvas`](canvas/) | GPU renderer | native · browser |
| [`ui`](ui/) | Rune components, editor chrome | native · browser |
| [`client`](client/) | app logic shared by both shells | native · browser |
| [`platform`](platform/) | paths, environment, fetch | all, `cfg`-gated |

## The three-target rule

`doc`, `crdt` and `mcp` compile to **native**, **browser wasm** and **Workers wasm**. That
is what makes the requirement in `docs/specs/0009-mcp-surface.md` structural rather than
aspirational:

> *"The tool surface must be byte-identical across both. An agent script written against
> local MCP must run unchanged against remote."*

Local MCP runs in `apps/desktop` against the in-memory document. Remote MCP runs in
`apps/api` against the document's Durable Object. Same crate, one definition.

**So those three are platform-agnostic.** No filesystem, no `tokio`, no ambient I/O, no
assumption of threads. I/O is injected by the caller. Free to hold now, expensive to
retrofit — enforced in CI, not by memory.

## Growth path

When a crate gets big enough to hurt compile times, split the leaf into a `features/`
tier: decoupled crates with **zero cross-feature dependencies**, talking through `client`.
Do not create that tier before there is something to put in it.
