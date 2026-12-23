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

## Web

Talks `wgpu` directly, so the drawing code ports to WebGPU. The *embedding seam* still
rides Rune's experimental web compositor, so this is reduced risk, not insulation (D-025).
