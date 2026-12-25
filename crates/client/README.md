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

## The editing loop

[`Editor`] owns the document and is the only way to change it. Every mutation is a
[`Command`] that is checked against the document and lowered to `crdt::Op`s; the document
field is private and there is no mutable accessor, so *all edits go through commands* is a
property of the type rather than a rule to remember. MCP, the UI and sync therefore cannot
drift apart — there is one path.

```text
Command → lower (check, build inverse) → Ops → Document
                                           ↘ History (ours only)
```

### Two things that are consequences, not choices

**Undo is presence-aware** (`0008-collaboration.md`). Ops from another actor arrive through
`Editor::receive`, which applies them and records nothing. Our stack cannot hold a
collaborator's op because nothing on that path touches it — no filtering at undo time, so
there is nothing to forget to do.

**A deleted node never comes back.** A tombstone is permanent (D-035): once removed, every
op on a node is ignored regardless of stamp, which is what makes merge order-independent.
The recorded cost is that undo cannot resurrect. Undoing a delete re-creates the subtree
under **fresh ids** and reports the mapping, and selection follows it.

That second one has sharp edges, and two of them were found by the property suite rather
than by thinking:

- Re-creating under new ids invalidates ids held by *other* history entries, so a remap has
  to rewrite the whole of both stacks. Otherwise redo inserts a child under a tombstone and
  silently flattens the tree.
- Redo must restore a node **as it was taken, not as it was created**. Replaying the
  original insert loses everything written since — including a collaborator's edit, which
  is their work disappearing into our undo stack.

## Depends on

[`crdt`](../crdt/) today. [`doc`](../doc/), [`sync`](../sync/), [`mcp`](../mcp/),
[`canvas`](../canvas/), [`ui`](../ui/) and [`platform`](../platform/) as they are wired in.
