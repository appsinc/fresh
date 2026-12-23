//! Rune components: the editor chrome and the design-system primitives behind it.
//!
//! Draws only. App logic belongs in `client` — a component reaching for state is
//! a bug.
//!
//! Tailwind never appears in the editor UI (D-022): it is the serialisation, not
//! the interface. The Design panel matches Figma 1:1 — designers read `16`, not
//! `p-4`.
//!
//! Every surface exists in dark and light. All icons come from IconMCP, one icon
//! per meaning — never hand-drawn, never another library, never emoji.
//!
//! Source of truth for the screens is the Paper file CANVAS, not a screenshot in
//! a doc. See `docs/specs/0013-design-conventions.md`.

#![forbid(unsafe_code)]
