# apps/web

The **browser editor shell**: Rune compiled to `wasm32`, painting one
`<canvas data-rune-canvas>`.

The counterpart of [`desktop`](../desktop/) — same [`crates/client`](../../crates/client/),
different host. Between them they are the only two client shells, and neither may fork the
other: behaviour that exists in one and not the other is a prop, never a second copy.

## This is a build artifact, not a service

It compiles to a wasm bundle. [`site`](../site/) is the Worker that serves it. Keeping
those separate matters because they have different compile targets and entry points;
keeping `site` and the share renderer *together* matters because both parse the document
with `crates/doc` and must never drift apart.

## Rules

- **No frontend framework** (D-030). Rune is the UI framework. React or Solid would mean
  two UI systems competing for the same chrome.
- No app logic. Reaching for state means it belongs in `crates/client`.
- Platform differences go through [`crates/platform`](../../crates/platform/).

## Status

Rune grades its web GPU path **experimental** and falls back to the stable `CpuPainter`
where WebGPU is absent, so the editor degrades rather than breaks (D-025). Share pages
carry no wasm and ship at v1 regardless of this shell's readiness (D-026).
