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

**The class string**: `theme.rs` reads `@theme`, `family.rs` is the utility table as data,
`class.rs` parses, validates, canonicalises and serialises. A class outside the subset is
**preserved inert**, never dropped (D-055). `conflict.rs` is `tailwind-merge` semantics as
data — which class wins when two set the same thing.

`parse_classes` returns two values on purpose — document state and a report. Keeping them
apart is not tidiness: a v3 → v4 rename is reported once on import and never again, so a
list carrying its own report cannot equal its re-parse. The round-trip property test found
that on its first run.

**The JSX front end**, in `jsx/`: `parse.rs` (source to tree, and the 15 rules), `print.rs`
(tree back to source), `props.rs` (`export const props`, the type system), `cva.rs` (the
variant tables), `ids.rs` (identity reconciliation), `frame.rs` (per-frame isolation).

**Component expansion**, in `jsx/expand.rs`: instances resolved against a `Library`, props
bound, slots filled, variants selected, class conflicts settled.

## Two guarantees worth stating plainly

**Expansion is a view, never an edit.** The CRDT owns the authored tree; the expanded tree
is derived and discarded. `expand` takes `&Tree` and the authored tree is not reachable from
its output, so this is a type-level fact rather than a convention. A property test asserts
it over generated documents.

**A round trip preserves the file, not merely the tree.** These are different claims, and
the difference was a real bug: `print_frame` once emitted `name: {}` for every declared prop
and `function Button()` for the signature, deleting a component's type system and leaving
its body referring to unbound identifiers. The tree-level property test passed throughout,
because the tree did not hold what was being lost. `tests/jsx_roundtrip.rs` now asserts both.

## What does not exist yet

The **tree-aware merge driver** — merging two JSX files line-by-line produces nonsense, so
Artifacts gets a structural merge registered through `.gitattributes`
(`docs/specs/0007-cloudflare.md`). It is specified and not written.

