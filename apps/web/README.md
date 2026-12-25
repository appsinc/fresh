# apps/web

The **browser editor shell**: Rune compiled to `wasm32`, painting one
`<canvas data-rune-canvas>`.

The counterpart of [`desktop`](../desktop/) — same [`crates/client`](../../crates/client/),
different host. Between them they are the only two client shells, and neither may fork the
other: behaviour that exists in one and not the other is a prop, never a second copy.

## This is a build artifact, not a service

It compiles to a wasm bundle. [`site`](../site/) is the Worker that serves it.

```sh
just web          # build the bundle into apps/web/dist/
just web-serve    # build it and serve apps/web/ on :8800
just web-size     # what it costs

just room         # a development room on ws://127.0.0.1:8810
just web-live     # the editor, for two tabs against that room
                  # :8800/?name=Mira and :8800/?name=Theo
```

## What exists

`document.rs` opens a **real JSX frame** through `crates/doc` and builds an `Editor` from
it with `Command`s — not a hand-written seed. `view.rs` draws the layer tree from
`client::tree::rows` using `ui::control::layer_row`. Neither file decides what a layer *is*
or how one is drawn; if it ever does, that is the fork this crate exists not to be.

`live.rs` holds the document **and its connection**: an `Editor` and a `sync::Link`, which
owns the outbound queue and the socket but no document of its own. Every edit takes the
same path — run the command, apply locally, record the ops for the room — because a
privileged channel is the thing that makes two clients disagree.

**Editing is one key.** `R` appends a mark to the selected layer's name, `↑`/`↓` move the
selection. A text field would be a second thing to get wrong while proving the first.

`peers.rs` draws **D-47**: a peer's cursor is the `SELECT` glyph in their colour with a name
tag under it, plus the avatar stack and the "N editing" count. The design lives in
`apps/desktop/src/screens/collab.rs`, which is another track's file and inside a binary, so
it is read and matched rather than imported.

## Cursors travel in document space

Two editors with different window sizes have to agree about where a cursor is, and **a
window is not a document**. The pointer is converted to a 1440 × 900 logical surface — the
artboard size the whole design system is drawn to — and converted back against the document
area's measured rect on the way out.

`Live::to_document` and `Live::to_screen` are the seam. When there is a viewport, they
become its transform and the constant stops being the answer; that is why the conversion
lives in two named functions rather than inline at the two call sites.

Peer cursors are attached at the **root**, not inside the document plate: an anchored
overlay has to escape its anchor's clipping ancestors, and a cursor clipped at the plate's
edge would vanish halfway through leaving rather than sliding out.

## Who you are comes from the URL

`?name=Mira`. Identity does not exist yet — `apps/auth` is written and has never run against
real infrastructure — so this is the honest stand-in: obviously provisional, and free to
replace. The **colour** deliberately does not come from there. A client that chose its own
could collide with a peer, so it is derived from the actor the room assigned, which every
editor already agrees on.

## Two tabs, one document

```sh
just room                       # terminal one
just web-live                   # terminal two, then open :8800 twice
```

Both tabs default to `ws://127.0.0.1:8810`. `?room=ws://127.0.0.1:9000` points one
somewhere else, which is the control that makes the convergence mean something: tabs in
different rooms must **not** converge.

### Three things the shell has to get right, and where they live

1. **A socket opens later than it is constructed.** `WebSocket::new` returns while the
   socket is still `CONNECTING`, so the `Sync` that asks for the document cannot be sent at
   construction — it would be refused as closed and the tab would sit on an empty document
   having never asked. `Live::tick` watches `is_open` for the transition instead, which
   needs no `onopen` callback and works identically against the native loopback, so it is
   testable with `cargo test`.
2. **A dropped socket is reopened, not mourned.** `Link` holds the queue, so the transport
   can be thrown away and replaced without losing an edit. Backoff doubles to a ceiling of
   eight seconds — a design tool is left open for hours and a laptop waking from sleep must
   not sit disconnected long after the network came back.
3. **The frame has to keep running.** The socket delivers on the browser's event loop, so
   the shell asks for a wake every 33ms and drains the buffer in `poll`. That is the worst
   case a remote edit waits, and it buys a `Vec` swap and a clock comparison.

## The two things that cannot be shared yet

1. **The editor screen.** `apps/desktop`'s is `screens::editor::live`, inside a **binary**,
   so this crate cannot import it. Until it moves into a library, "neither shell may fork
   the other" is aspiration rather than structure. `apps/desktop` is not ours to change.
2. **Rune's feature set.** `crates/ui` declares `rune.workspace = true`, which carries the
   workspace's `tooling` feature and all 64 of Rune's defaults — spellcheck, PDF preview,
   media, five image codecs. Cargo unifies features across the graph, so the
   `default-features = false` in *this* manifest does nothing on its own. See below.

## What the bundle costs

Measured on the pinned rev, release, `wasm-opt --strip-debug -Oz`:

| | raw | stripped | gzip -9 |
|---|---|---|---|
| as it builds today | 27.8 MB | 22.3 MB | **9.3 MB** |
| with Rune's defaults trimmed in `crates/ui` too | 15.0 MB | 11.9 MB | **4.8 MB** |

**Trimming is nearly half the bundle and it is one line in `crates/ui/Cargo.toml`.** That
file belongs to another path, so this crate carries its own trimmed declaration — correct
but inert until `ui` matches it.

4.8 MB gzipped is still not shippable. The remaining levers, in Rune's own build script:
`opt-level = "z"`, `panic = "abort"`, `-Z build-std` with `optimize_for_size`, and code
splitting. None has been tried here.

## Rules

- **No frontend framework** (D-030). Rune is the UI framework.
- No app logic. Reaching for state means it belongs in `crates/client`.
- Platform differences go through [`crates/platform`](../../crates/platform/).

## The GPU path

Rune grades its web GPU path experimental and **a single build falls back to `CpuPainter`
when WebGPU is absent** — the WebGL2 renderer was retired, so there is no second variant to
build (D-025).

Both paths are verified in a real browser. `?nogpu` hides `navigator.gpu` before the module
loads, which is how the fallback is reachable on a machine that has WebGPU — and somewhere
for a user with a misbehaving driver to go.
