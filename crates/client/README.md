# crates/client

The application itself: state, commands, selection, history, screens. Both shells are thin
wrappers around this.

## Contract

- **No platform code.** Paths, environment and network go through
  [`platform`](../platform/). This is what makes Windows and Linux a rollout step rather
  than a port (D-026).
- Shared by `apps/desktop` and `apps/web` without a fork. A behaviour that exists in one
  shell and not the other is a prop, never a second copy.
- Local-first. **Sign-in is a capability unlock, not a door** — the desktop editor works
  fully signed out (D-01 offers *Work offline*, D-05 offers *Local only*). The browser
  editor is the one surface where sign-in is mandatory, because there is no local file
  story in a tab at v1.

## Depends on

[`doc`](../doc/), [`crdt`](../crdt/), [`sync`](../sync/), [`mcp`](../mcp/),
[`canvas`](../canvas/), [`ui`](../ui/), [`platform`](../platform/).
