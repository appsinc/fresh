# apps/web

One Worker, two hostnames, one deploy.

| Hostname | Serves | Cookie |
|---|---|---|
| `app.` | the editor — Rune compiled to `wasm32`, painting one `<canvas data-rune-canvas>` | **host-only** session cookie |
| `view.` | public share pages — server-rendered HTML from `crates/doc` | none |

## Why these are one app

Both parse the document with [`crates/doc`](../../crates/doc/). Separate deploys would let
the share renderer drift onto an older parser than the editor — a share link that renders
differently from the file. Merging them makes that skew impossible.

The hostnames are split for **cookie isolation, not deployment** (D-031). Share pages
render attacker-controlled content; serving them from the hostname that holds the session
cookie would turn any renderer injection bug into session theft. The session cookie must
be host-only — a `.canvas.design` domain cookie defeats the split entirely.

## Rules

- **No frontend framework** (D-030). Rune is the UI framework. React or Solid would mean
  two UI systems competing for the same chrome.
- Rune for anything interactive, server-rendered HTML for anything public, **no third UI
  system**. If a share page needs real interactivity, the answer is the wasm editor in
  read-only mode.
- "No framework" is not "no JS": the wasm boot shell, the share page's frame switcher and
  *Open in app*, and the auth forms each need a little. Dozens of lines, vanilla.
- Document data comes from `apps/api` over a **service binding**, never public HTTPS.

## Status

Rune grades its web GPU path **experimental** and falls back to the stable `CpuPainter`
where WebGPU is absent, so the editor degrades rather than breaks. **Share pages carry no
wasm and ship at v1 regardless of the browser editor's readiness** (D-025, D-026).
