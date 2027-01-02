# Fresh — task entry points. Logic lives in `cargo xtask` so it runs identically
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
# **`goldens` is excluded, and has its own recipe.** It renders through a real
# GPU adapter; CI has none, so `just goldens` runs in a job that installs
# lavapipe first. Swept in here it fails with `no GPU adapter — these tests
# need a real one`, in a job that was never set up to have one — and it ran
# twice, since the goldens job already covers it. `just ci` runs both.
test:
    @if command -v cargo-nextest >/dev/null 2>&1; then cargo nextest run --workspace --exclude goldens; else cargo test --workspace --exclude goldens; fi

# The suite, narrowed to what a change can have broken.
#
# **The cost here is the build, not the tests.** The whole suite runs in about
# two and a half seconds; the minutes go on compiling 313 crates to get to it.
# So this selects *crates to compile and test*, not tests to run — a change in
# `xtask` compiles 1 crate instead of 313, in `desktop` 185.
#
# **It narrows backwards.** A change to `doc` does not mean "test doc": every
# crate that compiles against it has had its behaviour changed underneath, so
# the selection is the change plus everything that depends on it. And it fails
# open — an unrecognised path, an empty diff, or any error at all selects the
# whole workspace, because running too much costs minutes while running too
# little reports green on code nobody compiled.
#
# `just test` stays the full run, and main uses it.
test-affected base="origin/main":
    #!/usr/bin/env bash
    set -euo pipefail
    args=$(cargo xtask affected --base "{{base}}")
    if [ -z "$args" ]; then
      echo "nothing to run here — the change is covered by another job"
      exit 0
    fi
    echo "cargo nextest run $args"
    if command -v cargo-nextest >/dev/null 2>&1; then
      cargo nextest run $args
    else
      cargo test $args
    fi

# Everything CI runs. Run before you push.
#
# `test-live` is last because it is the only step needing Docker and wrangler;
# everything cheap fails first.
ci: fmt-check lint test guard wasm test-wasm auth-check goldens test-live
    @echo "ci clean"

# The exact canvas path, pixel-diffed against real Chrome.
#
# Needs a GPU and a Chrome. Both are present on a developer machine and on a
# GitHub runner; `CHROME` points at the binary when it is somewhere unusual.
# Fails rather than skips when either is missing — a golden suite that skips is
# a golden suite that passes while wrong.
goldens:
    cargo test -p goldens

# apps/api against the real stack: real Postgres, a real Durable Object, real
# tokens from apps/auth over the service binding.
#
# Brings the stack up first rather than assuming it, because a suite that needs
# four manual steps is a suite nobody runs — which is exactly why this app had
# no tests for four rounds.
test-live: dev-up
    # **Every integration suite is named here.** `--test` is a allow-list, so
    # a new file in `apps/api/tests/` runs nowhere until it is added — and the
    # run still reports `ok`, just with fewer tests. Splitting `live.rs` once
    # silently dropped eight. `cargo xtask check` now fails when a suite in
    # that directory is missing from this line.
    cargo test -p api --test live --test share_live --test comments_live --test manage --test transports --test feed --test assets_live --test import_live

fmt-check:
    cargo fmt --all -- --check

# --- guardrails -------------------------------------------------------------

# Architecture rules from docs/specs/0014-system-design.md.
guard:
    cargo xtask check

# Prove the portable crates and both Workers still build for wasm32.
wasm:
    cargo check --quiet --target wasm32-unknown-unknown -p doc -p crdt -p client -p mcp -p site -p api

# Licences and security advisories. Needs `cargo install cargo-deny`.
deny:
    cargo deny check

# --- running things ---------------------------------------------------------

# **Signed, or the Keychain asks for your login password every launch.**
#
# A Keychain item's ACL names the code identity of the app that created it.
# `cargo build` leaves an ad-hoc, linker-signed binary whose identity is a
# cdhash — a different one after every build — so the ACL can never match and
# macOS falls back to asking. Nothing you have installed does this, because
# nothing you have installed is relinked between launches.
#
# Signing with a stable identity is the whole difference between one
# "Always Allow" and a prompt every time. No identity on the machine (CI, a
# fresh checkout) is not an error: it builds and runs, and says what you lose.
# **A bundle, not the bare binary.** `target/debug/desktop` is a loose Mach-O:
# macOS has no Info.plist to read, so the Dock showed a blank placeholder
# labelled `desktop`, and the process stayed a child of this shell so a Terminal
# window sat under the app until it quit. `cargo xtask app` wraps the same
# binary in `Fresh.app` with the real icon and identifier, and `open` hands it
# to launchd.
# A fresh build of the app, against **production** (D-080), relaunched.
#
# **Quits a running copy first, and that is the whole point.** `open` on a
# bundle that is already running *activates* it — launchd does not replace the
# process — so without the quit you rebuild, watch the old binary come to the
# front, and conclude your change did nothing. That cost a debugging detour
# once already; the only reliable tell was comparing the process start time
# against the binary's mtime.
#
# Use `just dev-desktop` to point the same bundle at the local stack instead.
desktop:
    #!/usr/bin/env bash
    set -euo pipefail
    id=$(security find-identity -v -p codesigning 2>/dev/null | awk 'NR==1 && /\)/ {print $2}')
    if [[ -n "${id:-}" ]]; then
      app=$(cargo xtask app --sign "$id" | tail -1)
    else
      echo "no code-signing identity: the Keychain will prompt on every launch" >&2
      app=$(cargo xtask app | tail -1)
    fi
    osascript -e 'tell application "Fresh" to quit' >/dev/null 2>&1 || true
    open "$app"
    # Proof the thing now running is the thing just built, rather than a
    # window that merely came to the front.
    sleep 1
    pid=$(pgrep -f "Fresh.app/Contents/MacOS/Fresh" | head -1 || true)
    if [[ -n "${pid:-}" ]]; then
      echo "Fresh is running against production (pid $pid, built $(date -r "$app/Contents/MacOS/Fresh" '+%H:%M:%S'))."
    else
      echo "Fresh did not come up — look at Console.app" >&2
      exit 1
    fi

# The app against the local stack, relaunched — the loop for building a screen.
#
# `just dev-up` first (it is a dependency, so it is already running or it is
# started here), then the same signed bundle `just desktop` makes, with the two
# URLs pointed at `localhost`. **D-080 keeps production the default**, which is
# why reaching the local stack takes a recipe named for it rather than a flag
# somebody forgets to unset.
#
# `open --env`, because `open` hands the bundle to launchd and launchd does not
# inherit this shell. Running the executable inside the bundle directly would
# inherit the environment and lose the Keychain ACL that the bundle identity
# gives us (D-081) — a password prompt on every launch.
#
# Quits a running copy first, so this reads like a dev server: change code, run
# it again, click.
dev-desktop: dev-up
    #!/usr/bin/env bash
    set -euo pipefail
    id=$(security find-identity -v -p codesigning 2>/dev/null | awk 'NR==1 && /\)/ {print $2}')
    if [[ -n "${id:-}" ]]; then
      app=$(cargo xtask app --sign "$id" | tail -1)
    else
      echo "no code-signing identity: the Keychain will prompt on every launch" >&2
      app=$(cargo xtask app | tail -1)
    fi
    osascript -e 'tell application "Fresh" to quit' >/dev/null 2>&1 || true
    open "$app" --env FRESH_AUTH_URL=http://localhost:8787 \
                --env FRESH_API_URL=http://localhost:8788
    echo "Fresh is running against the local stack (auth :8787, api :8788)."
    echo "Sign in with email and password — the local auth server has no real OAuth keys."

# --- shipping ------------------------------------------------------------
#
# The release pipeline runs itself on every push to `main` — these are for
# looking at what it would do, and for reproducing a build locally.

# What the next release would be, and the changelog it would carry.
#
# Reads the Conventional Commits since the last tag. Prints nothing to release
# when there is nothing to release, which is what makes the workflow safe to arm
# on every push.
plan:
    cargo xtask release plan

# The signed, notarized-shaped artifact, built the way CI builds it.
#
# Without a Developer ID this produces an ad-hoc signed image that runs here and
# nowhere else — which is the honest local result, not a broken one.
dmg:
    #!/usr/bin/env bash
    set -euo pipefail
    id=$(security find-identity -v -p codesigning 2>/dev/null | awk 'NR==1 && /\)/ {print $2}')
    if [[ -n "${id:-}" ]]; then
      cargo xtask app --release --sign "$id"
      cargo xtask dmg --app target/release/Fresh.app --sign "$id"
    else
      echo "no code-signing identity: this image will not open on another Mac" >&2
      cargo xtask app --release
      cargo xtask dmg --app target/release/Fresh.app
    fi

# Sign a built binary with this machine's first code-signing identity.
sign bin:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "$(uname)" == "Darwin" ]] || exit 0
    id=$(security find-identity -v -p codesigning 2>/dev/null | awk 'NR==1 && /\)/ {print $2}')
    if [[ -z "${id:-}" ]]; then
      echo "no code-signing identity: the Keychain will prompt on every launch" >&2
      exit 0
    fi
    # The identifier is fixed to the Keychain service name so the ACL, the
    # bundle and the stored secret all agree on what this application is.
    codesign --force --sign "$id" --identifier ai.freshdesign.fresh "{{bin}}"

# The TypeScript Worker — the only JS package in the repo.
auth:
    cd apps/auth && bun run dev

# Typecheck and test apps/auth. Part of `just ci`.
#
# The tests talk to real Postgres because docker/compose.yml runs the real
# thing and a mocked database proves nothing about the system we ship
# (AGENTS.md, Testing). If it is not up this FAILS and says so, rather than
# skipping quietly — a silently skipped suite reads as a passing one.
auth-check:
    #!/usr/bin/env bash
    set -euo pipefail
    cd apps/auth
    [ -d node_modules ] || bun install
    bun run typecheck
    if ! (exec 3<>/dev/tcp/127.0.0.1/5433) 2>/dev/null; then
      echo "apps/auth tests need Postgres on 5433. Run: just db-up" >&2
      exit 1
    fi
    bun run migrate
    bun run test

# What an interaction costs us, measured against the budgets in
# 0005-canvas-renderer.md. Exits non-zero when anything is over, because a
# budget that does not fail anything is a note (AGENTS.md).
#
#   just bench            20k iterations, a 10k-node scene
#   just bench 5000 1000  quicker, smaller
bench iterations="20000" nodes="10000":
    cargo run --release -q -p canvas --example bench -- {{iterations}} {{nodes}}

# The presentation half: input to the drawable actually reaching the screen.
#
# **Opens a real window and needs it visible and frontmost.** Photon latency is
# when light leaves the display, so a drawable that never reaches a screen has
# no such moment — macOS reports presentedTime == 0.0 and the harness refuses to
# report the submit half in its place. It cannot run headless or in CI.
bench-photon:
    cargo build -q -p desktop --release
    cargo run --release -q -p desktop --example photon

# Both halves together, so neither can be quoted as the whole number.
bench-all iterations="20000" nodes="10000": (bench iterations nodes)
    @just bench-photon

# Regenerate apps/auth's schema from its better-auth config.
auth-schema:
    cd apps/auth && bun run schema:generate

auth-install:
    cd apps/auth && bun install

# --- parallel work ----------------------------------------------------------

# Create a worktree for parallel work: `just worktree spike/durable-objects`.
#
# docs/ is a separate nested repository and is gitignored here, so a worktree
# gets none of it. We symlink it, which means every worktree reads and writes the
# same single docs checkout — one planning record, no divergent copies.
worktree branch:
    #!/usr/bin/env bash
    set -euo pipefail
    name="$(echo '{{branch}}' | tr '/' '-')"
    dir="../fresh-wt-${name}"
    git worktree add -b '{{branch}}' "$dir"
    ln -s "$(pwd)/docs" "$dir/docs"
    echo "worktree: $dir  (docs/ symlinked to the main checkout)"

worktree-list:
    git worktree list

# Remove a worktree: `just worktree-rm spike/durable-objects`
worktree-rm branch:
    #!/usr/bin/env bash
    set -euo pipefail
    name="$(echo '{{branch}}' | tr '/' '-')"
    dir="../fresh-wt-${name}"
    rm -f "$dir/docs"
    git worktree remove "$dir"

# The browser editor: wasm, bindings, and a static folder to serve.
#
# Rune creates the canvas itself, so index.html only boots the module.
web:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -p web --target wasm32-unknown-unknown --profile wasm-release
    wasm="target/wasm32-unknown-unknown/wasm-release/web.wasm"
    hash="$(shasum -a 256 "$wasm" | cut -c1-12)"
    rm -rf apps/web/public/dist
    mkdir -p "apps/web/public/dist/${hash}"
    PATH="$(dirname "$(asdf which cargo 2>/dev/null || command -v cargo)"):$HOME/.cargo/bin:$PATH" wasm-bindgen \
        --target web --no-typescript \
        --out-dir "apps/web/public/dist/${hash}" \
        "$wasm"
    sed "s|./dist/web.js|./dist/${hash}/web.js|g" apps/web/index.html > apps/web/public/index.html
    echo "web bundle ready: apps/web/public/dist/${hash}/"

# Serve it. Any static server does; python is the one every machine has.
web-serve: web
    @echo "http://localhost:8800"
    cd apps/web/public && python3 -m http.server 8800

# A development document room, over a real WebSocket.
#
# `sync::Room` is the contract `apps/api`'s DocRoom implements; this serves it
# on a socket so two browser tabs can converge without auth or Postgres. It is
# **not** the Durable Object, and `crates/sync/src/room.rs` says why.
room port="8810":
    cargo run -p sync --example room -- {{port}}

# Two browsers in one document: the room, then the editor.
#
# Run `just room` in one terminal and this in another, then open the printed URL
# in two tabs. Both tabs default to ws://127.0.0.1:8810; `?room=` points one
# somewhere else, which is the control that makes the convergence mean something.
web-live: web
    @echo "http://localhost:8800  (two tabs; needs 'just room' alongside)"
    cd apps/web/public && python3 -m http.server 8800

# What the bundle costs, measured rather than guessed.
web-size: web
    @cd apps/web/public/dist && \
      printf 'raw      %s\n' "$(du -h web_bg.wasm | cut -f1)" && \
      printf 'gzipped  %s\n' "$(gzip -9 -c web_bg.wasm | wc -c | awk '{printf "%.1f MB", $1/1048576}')"

# The public Worker, under a real runtime.
#
# `--local-upstream` is not optional: miniflare serves one origin and rewrites
# both the URL host and the `Host:` header to localhost, so without it every
# request looks like the apex and the `view.` half is unreachable. The hostname
# split is the whole design (D-031), so a local run that cannot exercise it
# proves the wrong thing.
site:
    cd apps/site && wrangler dev --port 8799 --local --local-upstream view.fresh.new

# Build the Worker's wasm without running it.
site-build:
    cd apps/site && worker-build --release

# --- local services ---------------------------------------------------------

# Idempotent: a Postgres already listening on 5433 is the one we want.
#
# CI supplies its own through a service container, and `docker compose up`
# would fail binding a port that is already allocated — which reads as a broken
# compose file rather than a database that is already there.
db-up:
    #!/usr/bin/env bash
    set -euo pipefail
    if (exec 3<>/dev/tcp/127.0.0.1/5433) 2>/dev/null; then
      echo "postgres already on 5433"; exit 0
    fi
    docker compose -f docker/compose.yml up -d

db-down:
    docker compose -f docker/compose.yml down

# Apply both migration sets to the local database.
#
# apps/auth's **and** apps/api's, in that order, into one database — `file`
# references `organization`, so the order is a foreign key and not a
# preference. See `xtask/src/migrate.rs` for why this is not the bun runner.
migrate:
    cargo run -q -p xtask -- migrate

# The whole backend, locally, with **no credentials**: Postgres, apps/auth and
# apps/api, with the service binding between them resolved.
#
# This is what `0014-test-harness` means by one command. Before it, running
# apps/api at all took four undocumented steps and nobody had done them — which
# is why that app had no integration tests for four rounds.
#
# **Two wrangler sessions, not one.** A single session can host both Workers,
# but only the primary gets a port, and the tests have to reach `apps/auth`
# directly to mint a token. Two sessions each get their own port and the
# service binding still resolves through wrangler's dev registry — verified,
# because `/me` cannot answer without fetching the JWKS over that binding
# (D-031 forbids reaching apps/auth over public HTTPS).
#
# Each is started from its own directory: `worker-build` resolves its manifest
# from the working directory and finds the *workspace* Cargo.toml from anywhere
# else, failing with "missing field `package`".
dev: dev-up
    @echo "api  http://localhost:8788"
    @echo "auth http://localhost:8787"
    @echo "logs target/api.log, target/auth.log — `just dev-stop` to stop"

# **The CI gates, on the OS that runs them.** Run this before pushing.
#
# Every gate run on a Mac is evidence about a Mac. Four separate failures
# reached CI because they were checked here and only break there: a keychain
# with no Secret Service, goldens with no GPU, a `use super::*` left unused by
# a Linux-only `cfg`, and a clippy lint. Each cost a push, a wait and a read to
# learn one fact.
#
# Mirrors `.github/workflows/ci.yml`: the same toolchain, the same system
# libraries, lavapipe for the goldens' Vulkan device, real Chrome for their
# pixel diff, and a Postgres sidecar for `crates/store`. amd64 even on Apple
# Silicon, because the runners are x86_64 and Chrome ships for amd64 only.
#
# The cargo cache lives in a volume, so the first run is slow and the rest are
# not. `just ci-linux-rebuild` after changing the image.
ci-linux:
    #!/usr/bin/env bash
    set -uo pipefail
    docker image inspect fresh-ci >/dev/null 2>&1 \
      || docker build -f docker/ci-linux.Dockerfile -t fresh-ci docker/
    docker volume create fresh-ci-target >/dev/null
    docker volume create fresh-ci-cargo  >/dev/null
    docker network create fresh-ci-net   >/dev/null 2>&1 || true
    docker rm -f fresh-ci-pg >/dev/null 2>&1 || true
    docker run -d --name fresh-ci-pg --network fresh-ci-net \
      -e POSTGRES_USER=fresh -e POSTGRES_PASSWORD=fresh -e POSTGRES_DB=fresh \
      --health-cmd "pg_isready -U fresh" --health-interval 2s \
      postgres:18-alpine >/dev/null
    for i in $(seq 1 30); do
      [ "$(docker inspect -f '{{{{.State.Health.Status}}}}' fresh-ci-pg)" = healthy ] && break
      sleep 1
    done
    docker run --rm -v "$PWD":/w -w /w --network fresh-ci-net \
      -v fresh-ci-target:/t -v fresh-ci-cargo:/root/.cargo/registry \
      -e CARGO_TARGET_DIR=/t \
      -e DATABASE_URL=postgresql://fresh:fresh@fresh-ci-pg:5432/fresh \
      fresh-ci bash docker/ci-linux.sh
    code=$?
    docker rm -f fresh-ci-pg >/dev/null 2>&1 || true
    exit $code

ci-linux-rebuild:
    docker build --no-cache -f docker/ci-linux.Dockerfile -t fresh-ci docker/

# Bring the stack up in the background and wait until both Workers answer.
#
# What CI and `just test-live` use. Exits non-zero if either never comes up,
# naming its log, rather than leaving a suite to fail with a connection error.
dev-up: db-up migrate
    #!/usr/bin/env bash
    set -euo pipefail
    export PATH="$HOME/.cargo/bin:$PATH"
    [ -d apps/auth/node_modules ] || (cd apps/auth && bun install)
    if [ ! -f apps/auth/.dev.vars ]; then
      cp docker/dev-vars.example apps/auth/.dev.vars
      echo "created apps/auth/.dev.vars from docker/dev-vars.example (placeholders, no real keys)"
    fi
    mkdir -p target
    up() { curl -fsS -m 2 "http://127.0.0.1:$1/health" >/dev/null 2>&1; }
    if up 8787 && up 8788; then echo "already up"; exit 0; fi
    # Backgrounded in a subshell with both streams redirected to files, so the
    # recipe returns as soon as the health checks pass rather than waiting on a
    # server that is meant to keep running. `disown` was tried here and is
    # wrong: under `set -euo pipefail` it takes the recipe down with it.
    # **`-y`, because npx prompts.** Without a local wrangler, npx asks "Ok to
    # proceed?" before fetching it — and this subshell has stdin on /dev/null,
    # so the prompt reads EOF and dies without writing a line to the log. The
    # failure presents as "the stack did not come up" with an empty log, which
    # names nothing. apps/api has no node_modules at all, so it always fetches.
    up 8787 || (cd apps/auth && npx -y wrangler dev --port 8787 \
      > ../../target/auth.log 2>&1 </dev/null &)
    # `vars` in wrangler.jsonc are the *deployed* identifiers, so the local
    # stack overrides them here. Without this the local API advertises
    # auth.freshdesign.ai, and a token minted on :8787 is refused for the wrong
    # audience — which reads as a broken test rather than a misrouted one.
    up 8788 || (cd apps/api  && npx -y wrangler dev -c wrangler.jsonc --port 8788 \
      --var API_RESOURCE:http://localhost:8788,http://localhost:8788/mcp \
      --var MCP_RESOURCE:http://localhost:8788/mcp \
      --var AUTH_URL:http://localhost:8787 \
      > ../../target/api.log 2>&1 </dev/null &)
    for i in $(seq 1 90); do
      sleep 2
      if up 8787 && up 8788; then
        echo "stack up on :8787 and :8788 after $((i * 2))s"; exit 0
      fi
    done
    # **Order matters, and getting it wrong cost a day.** `2>/dev/null >&2`
    # sends stderr to /dev/null and *then* points stdout at where stderr now
    # goes — so both land in the bin. The recipe discarded the log and then
    # said the log was empty, which sent three CI runs chasing the wrong fault.
    echo "the stack did not come up — see target/auth.log and target/api.log" >&2
    for log in target/auth.log target/api.log; do
      echo "===== $log =====" >&2
      if [ -s "$log" ]; then tail -40 "$log" >&2; else echo "(no output at all)" >&2; fi
    done
    exit 1

dev-stop:
    @pkill -f "wrangler dev" 2>/dev/null || true
    @echo "stopped"

# The portable crates' tests on wasm32. `just wasm` proves they compile; this
# proves they behave (AGENTS.md). Needs `cargo install wasm-bindgen-cli`.
#
# `doc`, `sync` and `client`, and the omissions have reasons: `crdt`'s whole
# suite is the proptest convergence property, and proptest forks a process and
# writes a failure-persistence file, so it cannot build for wasm32 at all.
# Adding `-p crdt` here would run zero tests and exit 0 — green and meaningless.
# `mcp` has no tests yet. Both are follow-ups in 0014-test-harness.
#
# What runs on wasm32 is every suite that is not itself a proptest harness:
# `client`'s unit and integration tests and `sync`'s offline suite all run
# there, while `client/tests/properties.rs` and `sync/tests/convergence.rs` are
# `cfg(not(wasm32))` for the fork reason above. The code under test is the same
# either way, which is the point.
test-wasm:
    cargo test --target wasm32-unknown-unknown -p doc -p sync -p client -p mcp

# Non-destructive production endpoint smoke check before sending invites (0049).
smoke-prod:
    bash scripts/smoke-prod.sh
