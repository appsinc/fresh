# apps/

Five directories, four deployables. Each is a **thin shell** — app logic lives in
`../crates/`, and a shell that starts accumulating logic is a bug.

| Directory | Language | Target | Deployed as |
|---|---|---|---|
| [`desktop`](desktop/) | Rust | native binary | the macOS app (v1), Windows + Linux (v1.1) |
| [`web`](web/) | Rust | `wasm32` | **a build artifact** — the browser editor bundle, served by `site` |
| [`site`](site/) | Rust | Worker | the apex and `view.` |
| [`api`](api/) | Rust | Worker | `api.` |
| [`auth`](auth/) | TypeScript | Worker | `auth.` |

`desktop` and `web` are the two **client shells** — symmetric, both thin over
`crates/client`, one native and one wasm. `site` is the Worker that serves `web`'s bundle
and renders public share pages.

**Any call between the Workers uses a Cloudflare service binding.** Public HTTPS is only
for clients genuinely outside the edge: a browser, the desktop app, an agent harness
calling remote MCP.

Full design in `docs/specs/0014-system-design.md`.
