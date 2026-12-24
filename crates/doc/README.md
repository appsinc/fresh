# crates/doc

The document format: a **declarative-only JSX subset** plus a **constrained, enumerable
Tailwind subset**. Parse, validate, serialise.

This is the most expensive crate in the system to get wrong, which is why it is the first
one written and why it is platform-agnostic.

## Contract

- Compiles to **native, browser wasm and Workers wasm** — the three-target rule.
- **No filesystem, no `tokio`, no ambient I/O, no threads.** I/O is injected by the caller.
- Never a CSS or JavaScript engine (D-003). We compile an enumerable subset — no arbitrary
  expressions, no `.map()`, no hooks (D-019).
- The round-trip guarantee is this crate's job: parse to tree, serialise back, and what is
  allowed to differ is specified, not discovered.

## The specs are normative

`docs/specs/0004-tailwind-subset.md` and `docs/specs/0004-jsx-subset.md`. Where this crate
disagrees with them, the spec is right and the code is a bug. Do not widen the subset here;
widen the spec, then the code.

## What exists

The **class string**: `theme.rs` reads `@theme`, `family.rs` is the utility table as data,
`class.rs` parses, validates, canonicalises and serialises. A class outside the subset is
**preserved inert**, never dropped (D-055).

`parse_classes` returns two values on purpose — document state and a report. Keeping them
apart is not tidiness: a v3 → v4 rename is reported once on import and never again, so a
list carrying its own report cannot equal its re-parse. The round-trip property test found
that on its first run.

## What does not exist yet

The JSX front end over `oxc_parser`, and the **tree-aware merge driver** — merging two JSX
files line-by-line produces nonsense, so Artifacts gets a structural merge registered
through `.gitattributes` (`docs/specs/0007-cloudflare.md`). Both are specified.

