# apps/site

The public Worker. One deploy, two hostnames.

| Hostname | Serves | Cookie |
|---|---|---|
| the apex | the [`web`](../web/) wasm bundle | **host-only** session cookie |
| `view.` | public share pages, rendered to plain HTML from [`crates/doc`](../../crates/doc/) | none |

## Why these are one app

Both parse the document with `crates/doc`. Separate deploys would let the share renderer
drift onto an older parser than the editor — a share link that renders differently from
the file. Merging them makes that skew impossible. Unchanged static assets are not
re-uploaded, so the large wasm bundle does not make share fixes expensive.

## Why the hostnames are split anyway

For **cookie isolation, not deployment** (D-031). Share pages render attacker-controlled
content; served from the hostname that holds the session cookie, any renderer injection
bug becomes session theft. The session cookie must be **host-only** — a `.fresh.new`
domain cookie defeats the split entirely.

The declarative-only JSX subset is a second line of defence, not the first. CSS and
embedded SVG remain live surfaces.

## What exists

| File | What |
|---|---|
| `render.rs` | the document tree to HTML, with an **allow-list** of elements and attributes |
| `css.rs` | the Tailwind subset to real CSS — the **exact** path, not the canvas's fast path |
| `page.rs` | the share page, the D-66 password gate, and the two error pages |
| `serve.rs` | routing and the hostname split, pure and synchronous so it tests without a runtime |
| `documents.rs` | where the data comes from: the service binding, and a fixture |
| `form.rs` | reading the gate's one form field |

## Two API routes this needs, which do not exist

`apps/api` is path A's to write (`docs/paths.md`), so the contract is stated rather than
added. `GET /view/:token` already resolves a token and returns a file's name and
`documentId` — it stops short of the content, because the document lives in a Durable
Object, and nothing verifies a share password because the hash is in Postgres.

| Route | Returns |
|---|---|
| `GET /view/:token/source` | `{ "name", "source" }` — the frame's JSX. 401 when gated, 404 otherwise |
| `POST /view/:token/unlock` | the same body for a correct password; 401 wrong; 404 unknown |

Everything above that line is built and tested. `documents::Binding` is written against this
contract and needs only those routes to go live.

## Running it

`just site` — and the `--local-upstream` in that recipe is **not optional**. Miniflare
serves one origin and rewrites both the URL host and the `Host:` header to localhost, so
without it every request looks like the apex and the `view.` half is unreachable. The
hostname split is the whole design, so a local run that cannot exercise it proves the wrong
thing.

## Rules

- Server-rendered HTML only on `view.` — *"no viewer app needed"*
  (`docs/specs/0007-cloudflare.md`). Zero wasm, indexable, works on an old phone.
- **Rune for anything interactive, server-rendered HTML for anything public, no third UI
  system.** If a share page ever needs real interactivity, the answer is the `web` shell in
  read-only mode.
- "No framework" is not "no JS": the wasm boot shell, the frame switcher and *Open in app*
  need dozens of lines of vanilla.
- Document data comes from [`api`](../api/) over a **service binding**, never public HTTPS.
