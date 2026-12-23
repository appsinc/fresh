# crates/ui

Rune components: the editor chrome and the design-system primitives behind it.

## Contract

- **Draws only.** App logic belongs in [`client`](../client/). A component that reaches for
  state is a bug.
- **Tailwind never appears in the editor UI** (D-022). It is the serialisation, not the
  interface. The Design panel matches Figma 1:1 — designers read `16`, not `p-4`.
- Every surface exists in **dark and light**, paired by name.
- **All icons come from IconMCP.** Never hand-draw an SVG, use another icon library, or use
  emoji or text glyphs. One icon per meaning. If nothing fits, ask.
- **Artwork does not follow the app theme.** The user's design inside the canvas stays as
  they drew it when the editor switches between light and dark.

## Source of truth

The screens are the Paper file **CANVAS**, not a screenshot in a doc. Conventions in
`docs/specs/0013-design-conventions.md`, the inventory in `0013-v1-screens.md`, the panel
inventory in `0013-figma-parity.md`.
