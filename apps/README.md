# apps/

Four deployables. Three Rust, one TypeScript. Each is a **thin shell** — app logic lives in
`../crates/`, and a shell that starts accumulating logic is a bug.

| App | Language | Target | Hostname |
|---|---|---|---|
| [`desktop`](desktop/) | Rust | native binary | — |
| [`web`](web/) | Rust | Worker + `wasm32` | `app.` / `view.` |
| [`api`](api/) | Rust | Worker | `api.` |
| [`auth`](auth/) | TypeScript | Worker | `auth.` |

**Any call between these uses a Cloudflare service binding.** Public HTTPS is only for
clients genuinely outside the edge: a browser, the desktop app, an agent harness calling
remote MCP.

Full design in `docs/specs/0014-system-design.md`.
