#!/usr/bin/env bash
# The CI gates, on the OS that runs them.
#
# **Why this exists.** Every gate run on a Mac is evidence about a Mac. Four
# separate failures reached CI because they were checked here and only break
# there: a keychain with no Secret Service, goldens with no GPU, a `use
# super::*` left unused by a Linux-only cfg, and a clippy lint. Each cost a
# full push/wait/read cycle to find one bug.
#
# Mirrors .github/workflows/ci.yml. Run before pushing anything that touches
# CI, cfg attributes, or platform code.
set -uo pipefail

FAILED=()
gate() {
  local name=$1; shift
  printf '\n══ %s ══\n' "$name"
  if "$@"; then
    printf '✓ %s\n' "$name"
  else
    printf '✗ %s (exit %d)\n' "$name" "$?"
    FAILED+=("$name")
  fi
}

export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TERM_COLOR=never

# **Drop our own crates' artifacts; keep the dependencies'.**
#
# Two reasons, and either alone would be enough. Cargo fingerprints by mtime,
# and mtimes over a macOS bind mount are not reliable — a stale `platform` test
# binary ran against edited source and failed for a reason the source had
# already fixed, which is the worst kind of wrong answer because it looks like
# a real failure. And CI's rust-cache deletes workspace artifacts before saving
# anyway, so rebuilding them here is what the runner does too.
#
# Dependencies stay cached: that is where the minutes are.
for dir in apps/* crates/* xtask; do
  [ -f "$dir/Cargo.toml" ] || continue
  name=$(sed -n 's/^name *= *"\(.*\)"/\1/p' "$dir/Cargo.toml" | head -1)
  [ -n "$name" ] && cargo clean -p "$name" 2>/dev/null
done

# `crates/store` talks to a real Postgres, like the `test` job's service
# container does. Nothing here is mocked (AGENTS.md).
gate "migrate"  cargo xtask migrate
gate "fmt"      cargo fmt --all --check
gate "lint"     cargo clippy --workspace --all-targets -- -D warnings
gate "guard"    cargo xtask check
gate "test"     cargo nextest run --workspace --exclude goldens
gate "wasm"     cargo check -p doc -p crdt -p mcp --target wasm32-unknown-unknown
gate "goldens"  cargo test -p goldens

printf '\n═══════════════════════════════\n'
if ((${#FAILED[@]})); then
  printf 'FAILED: %s\n' "${FAILED[*]}"
  exit 1
fi
printf 'every gate passed on linux\n'
