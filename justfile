# CANVAS — task entry points. Logic lives in `cargo xtask` so it runs identically
# on macOS, Windows, Linux and CI. Install: `brew install just` (or `cargo install just`).
#
# Nothing here is required: every recipe is a cargo or bun command you can type.

default:
    @just --list

# --- daily loop -------------------------------------------------------------

# Typecheck the workspace. Faster than `build`; use this in the watch loop.
check:
    cargo check --workspace --all-targets

# Watch and recheck. Needs `cargo install cargo-watch`.
watch:
    cargo watch -x "check --workspace --all-targets"

fmt:
    cargo fmt --all

lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Tests. Uses nextest when installed, falls back to cargo test.
test:
    @if command -v cargo-nextest >/dev/null 2>&1; then cargo nextest run --workspace; else cargo test --workspace; fi

# Everything CI runs. Run before you push.
ci: fmt-check lint test guard wasm
    @echo "ci clean"

fmt-check:
    cargo fmt --all -- --check

# --- guardrails -------------------------------------------------------------

# Architecture rules from docs/specs/0014-system-design.md.
guard:
    cargo xtask check

# Prove the portable crates and both Workers still build for wasm32.
wasm:
    cargo check --quiet --target wasm32-unknown-unknown -p doc -p crdt -p mcp -p site -p api

# Licences and security advisories. Needs `cargo install cargo-deny`.
deny:
    cargo deny check

# --- running things ---------------------------------------------------------

desktop:
    cargo run -p desktop

# The TypeScript Worker — the only JS package in the repo.
auth:
    cd apps/auth && bun run dev

auth-install:
    cd apps/auth && bun install

# --- local services ---------------------------------------------------------

db-up:
    docker compose -f docker/compose.yml up -d

db-down:
    docker compose -f docker/compose.yml down
