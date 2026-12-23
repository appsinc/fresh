# apps/site

The public Worker. One deploy, two hostnames.

| Hostname | Serves | Cookie |
|---|---|---|
| `app.` | the [`web`](../web/) wasm bundle | **host-only** session cookie |
| `view.` | public share pages, rendered to plain HTML from [`crates/doc`](../../crates/doc/) | none |

## Why these are one app

Both parse the document with `crates/doc`. Separate deploys would let the share renderer
drift onto an older parser than the editor — a share link that renders differently from
the file. Merging them makes that skew impossible. Unchanged static assets are not
re-uploaded, so the large wasm bundle does not make share fixes expensive.

## Why the hostnames are split anyway

For **cookie isolation, not deployment** (D-031). Share pages render attacker-controlled
content; served from the hostname that holds the session cookie, any renderer injection
bug becomes session theft. The session cookie must be **host-only** — a `.canvas.design`
domain cookie defeats the split entirely.

The declarative-only JSX subset is a second line of defence, not the first. CSS and
embedded SVG remain live surfaces.

## Rules

- Server-rendered HTML only on `view.` — *"no viewer app needed"*
  (`docs/specs/0007-cloudflare.md`). Zero wasm, indexable, works on an old phone.
- **Rune for anything interactive, server-rendered HTML for anything public, no third UI
  system.** If a share page ever needs real interactivity, the answer is the `web` shell in
  read-only mode.
- "No framework" is not "no JS": the wasm boot shell, the frame switcher and *Open in app*
  need dozens of lines of vanilla.
- Document data comes from [`api`](../api/) over a **service binding**, never public HTTPS.
