# crates/canvas

The GPU renderer for canvas content. Node store, layout, culling, instance buffer.

## The one rule

**This crate must not depend on `rune`** (D-006). Only `rune-layout`, `rune-justify` and
`rune-motion`, which are Rune-independent. That is what keeps Rune a swappable shell — and
it is load-bearing while Rune is young.

## Contract

- **Canvas content is not Rune elements** (D-005). The canvas is a single Rune element
  owning a custom GPU draw, with our own node store behind it. Editor chrome is a normal
  Rune app and lives in [`ui`](../ui/).
- **Two render paths stay separate.** The fast path (LOD, approximations) must never
  silently converge with the exact path, which is what export and the CI pixel-diff against
  real Chrome measure.
- **Measure input-to-photon latency, not FPS.** That is where the native advantage lives.
- Numbers in the specs are budgets to design against unless labelled as measured. Do not
  promote a target to a measurement by restating it.

## It is `rune-gpu`, not `wgpu`

**Corrected 2026-12-24 by `0005-canvas-gpu-seam`.** This file used to say the crate "talks
`wgpu` directly". It does not, and could not: every GPU type crossing Rune's effect seam is
a `rune_gpu::` one — the device, the queue, the encoder, the render pass. `rune-gpu` is
Rune's own abstraction over Metal, DX12, Vulkan and WebGPU, and it is Rune-independent, so
depending on it keeps D-006.

This agrees with `0005-canvas-renderer.md`, which already argued against reintroducing
`wgpu` because it fights Rune's first-party backends.

## Web

The drawing code still ports to WebGPU, through `rune-gpu`'s WebGPU backend rather than
through `wgpu` directly. The *embedding seam* rides Rune's experimental web compositor, so
this is reduced risk, not insulation (D-025).

## What exists

- `view.rs` — pan and zoom, resolving to one uniform. A viewport change is a transform.
- `scene.rs` — the node store, emitting `rune_paint::Instance`, the 128-byte ABI.
- `render.rs` — one pipeline per target format, a persistent instance buffer, and a draw
  that goes *inside* a pass Rune already opened.

The `Compositor` that calls this lives in `apps/desktop`, because that trait is a `rune`
type and this crate may not name one.
