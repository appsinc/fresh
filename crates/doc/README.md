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

## Blocked on

The two subset specs, which `AGENTS.md` makes a gate before the editor:
`docs/todos/02-up-next/0004-tailwind-subset.md` and `0004-jsx-subset.md`. Do not start
guessing the grammar here — the subset decides what the compiler, the inspector and the
MCP write surface can each represent.

## Also lands here

The **tree-aware merge driver**. Merging two JSX files line-by-line produces nonsense, so
Artifacts gets a structural merge registered through `.gitattributes`
(`docs/specs/0007-cloudflare.md`).
