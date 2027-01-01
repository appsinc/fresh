# AGENTS.md

What every AI coding agent needs in every session. The rest is in the files below: open
the one that matches your task first, because not every tool loads it for you. Paths are
from the repo root.

## Project

**Fresh**: a native, GPU-rendered, MCP-first design tool for web product teams. A Figma
alternative where the design file *is* JSX + Tailwind CSS, so there is no handoff gap.
Built in Rust on the [Rune](https://github.com/anomalyco/rune) UI framework, macOS first.
Performance is the moat: native rendering, no browser, no GC. Local and personal use is
free and unlimited including unlimited MCP; team collaboration is paid. The backend is
entirely Cloudflare: Durable Objects for real-time collaboration, Artifacts for
git-compatible version control, R2 for assets, Workers for the API and public share links.

**Status as of 2026-12-26: production has its first real account, and the built app has not
yet made one.** All three Workers are live on `freshdesign.ai`, `auth.` mints tokens,
`api.` serves documents over a real Durable Object, the apex and `view.` are served by
`fresh-site`: against real Postgres through Hyperdrive, with Stripe and transactional
email working. `select count(*) from "user"` now returns **1**: a GitHub sign-in completed
through a browser on 2026-12-26, which created the user, the workspace, the membership and
an access token.

**Mind the gap in that sentence.** The whole flow was driven by a script that imitates
`apps/desktop/src/auth.rs` (dynamic registration, PKCE, a loopback listener), not by the
desktop binary. The server half is proven; **nobody has yet signed in from the app itself**,
which is what D-079 means by done. Two defects were in the way and both are fixed: a GitHub
client id transcribed with a `0` for the `O` (a 404 from GitHub), and `403 Missing or null
Origin` on consent (D-082). Both passed every test and every deploy.

**What signing in now reaches (D-086).** The app opens a *document*, not a gate: a new
account is given a project and a file the product names, `Inventive quartz`, and lands in
the editor on it, with D-06 one key away listing what is really in the workspace. The
desktop has an HTTP client, the keychain, a working D-01 and, for the first time, a
**WebSocket to a document's Durable Object** through `crates/sync`. An edit made there
survives a reconnect, proven from the desktop's own transport against the real route in
`apps/api`'s live suite.

Mind the gap in *that* sentence too: it is proven against `just dev-up`, and **production
has neither `POST /start` nor `/internal/identity` deployed**. Meanwhile **the other 60-odd
v1 screens are still static renders**, and nothing yet renames, moves or deletes a file.

That gap is what **D-079** exists to close, and it decides what you work on, see below.

**v1 ships macOS + web. v1.1 adds Windows + Linux** (D-026).

| Before you | Read |
| --- | --- |
| do anything at all | `docs/todos/01-in-progress/`, and the spec each open todo links |
| decide what to build next | **D-079** above: the next screen decides it, not the backlog |
| start a session when others may be running | `docs/handoff.md`, which track is free, what it owns, and how to claim it |
| create, move, or edit a spec, todo, or any other doc | `docs/AGENTS.md` |
| write any code at all | `docs/specs/0014-system-design.md`, the README of the `apps/` or `crates/` directory you are in, and **Testing** below |
| touch the document format, the compiler, or anything that parses a file | `docs/specs/0004-document-format.md`, and the two subset todos under `docs/todos/02-up-next/` |
| work on the canvas renderer | `docs/specs/0005-canvas-renderer.md`, `docs/specs/0003-architecture.md` |
| rely on anything about Rune | `docs/specs/0006-rune.md`, and re-verify first, see **Re-verify Rune** |
| work on sync, the CRDT, or versioning | `docs/specs/0008-collaboration.md` |
| add or change an MCP tool | `docs/specs/0009-mcp-surface.md`, `docs/braindump/0012-mcp-design-lessons.md`, and **A screen is not done until MCP can do it too** below |
| touch the backend | `docs/specs/0007-cloudflare.md`, `docs/specs/0014-system-design.md` |
| touch auth, teams, or tokens | `docs/specs/0014-system-design.md` (**The auth ↔ api contract**) |
| design, build or review a screen | `docs/specs/0013-design-conventions.md`, `docs/specs/0013-v1-screens.md`, `docs/specs/0013-figma-parity.md` |
| argue about scope | `docs/specs/0001-product.md`, `docs/specs/0010-roadmap.md`, `docs/specs/0000-decisions.md` |

## How we work: one screen at a time (D-079)

**Development is driven by the desktop app.** Take the next screen in the inventory, make it
actually work, then take the one after it. Build backend, API and other apps **to serve the
screen in hand**: never ahead of it.

**A screen is done when it works, not when it renders.** Done means a person using the built
desktop app can complete that screen's job against the deployed services, and the state it
produced survives a restart. A screen that paints correctly over a fixture has not been
started.

Three rules follow, and they are the point of the decision rather than decoration:

1. **Backend work needs a screen to justify it.** A todo no current screen needs goes to
   `docs/todos/03-backlog/`, however obviously correct it is. We have a deployed backend with
   no users in it because this rule did not exist.
2. **Ship proof it ran.** A screenshot of the **built app** in both themes, plus the state it
   wrote: a row, a token, a file. Not a headless render of a fixture. `just dev-up` gives you
   the whole backend locally with no credentials; production is one `wrangler deploy` away.
3. **One todo per screen**, named for it, not shipped until that screen works end to end.

The order is the screen inventory in `docs/specs/0013-v1-screens.md`, as **D-086** reorders
it: `D-01 Login`, then the landing: the editor on a real file, with `D-06 Dashboard` behind
it, and then `D-04 Connect your agent`. `D-02 Create account` and `D-03 First-run welcome`
move behind the landing, because sign-in opens a document rather than a gate. The batch
build order in that spec is superseded.

**Point at production while you work (D-080).** The app's defaults are
`auth.freshdesign.ai`, `api.freshdesign.ai`, `app.freshdesign.ai`. There are no customers, and
a local stack has twice told us something was fine when it was not, D-075's Hyperdrive cache
does not exist in `docker/compose.yml`, and D-077's unreachable handler was perfectly green
locally. Leaving production should take a deliberate override; reaching it should not.

**CI is the exception, and keeps its own stack.** `just dev-up` and `just test-live` stay on
Docker Postgres and `wrangler dev`: CI runs on every push and must not share a database with
the session you are clicking through. **Humans develop against production, automation tests
against a local stack.** This reverses the moment somebody who is not us signs in; see D-080
for the trigger.

**Why, in one line:** nothing demanded the work, so nothing checked it, and the two defects
that reached production (D-075, D-077) were invisible to a green suite *and* a green deploy,
surfacing only when something real ran. A screen refuses to work until it has what it needs,
which is a better specification than our guess about what the backend will want.

**What this does not relax.** The subset specs still gate the editor (D-003, D-019), the
canvas is still not Rune elements (D-005), and **Testing** below still applies, a screen that
works with no tests is not shipped either. D-079 changes what you pick up, not what counts as
finished.

## A screen is not done until MCP can do it too

**Anything a person can do by hand in the client, an agent must be able to do over MCP.**
Not an approximation of it, and not eventually: in the same todo, against the same screen,
before that screen is called finished. We are an MCP-first design tool (D-020): a capability
that exists only behind a mouse is a capability we have not actually shipped, because the
other half of our audience is an agent in Claude Code or Cursor that never sees the button.

This is the parity rule D-020 already implies, stated where it bites. D-020 makes Local and
Remote MCP one surface; this makes the *client* and that surface one product. The test is
mechanical: take the screen's inventory of actions: create, rename, move, delete, open,
share, switch, and name the tool for each. A gap is a task in the todo, not a footnote.

Two exclusions, and they are narrow. Something a person does *to look at things*, scroll,
resize a pane, collapse a rail: has no agent equivalent and needs no tool; an agent reads
state, it does not have a viewport. And anything v1 explicitly does not have (D-024) stays
absent on both sides rather than appearing on one.

### The tool surface is a token budget

**Every tool result is paid for out of the agent's context.** A design tool is the worst
case for this: a document is a deep tree, and the naive shape: one tool that returns
everything about everything: can spend more of an agent's window on one call than the
agent had planned for the whole task. Paper is the cautionary example our own users cite.

So the surface is designed against a budget, and **fewer tokens is a feature of equal
standing with correctness**:

- **Return what was asked for, at the depth asked for.** A default depth, an explicit
  `depth`, and a cap that is *documented* rather than silent. `find_nodes` capping at 200
  without saying so is in the Paper traps table below for exactly this reason: a truncated
  result that looks complete is worse than an error.
- **Identifiers over payloads.** Return ids and let the agent fetch the one subtree it
  needs. A list of 400 nodes with full styles is a list the agent cannot use.
- **One call should answer one question.** A tool that returns a document *and* its history
  *and* its members forces every caller to pay for the two thirds they did not want.
- **Write tools acknowledge, they do not re-render.** After a mutation, say what changed 
  id, version: not the whole tree back again.
- **Say what was omitted.** `total` beside `count`, a cursor, a note that depth was
  truncated. An agent can ask for more; it cannot know to ask when the result looks whole.

Quality is not what is traded away for this. A terse result that makes the agent issue four
more calls has saved nothing. The target is the smallest response that lets a competent
agent take the next step without guessing.

## The handoff: write it before the limit writes it for you

**Sessions die mid-work**: usage limits, token exhaustion, sleep, a crash.
Every one of those has happened here, more than once, and the cost is always
the same: the next session burns an hour reconstructing what the last one
knew. The cure is a standing rule:

**When a limit is near, or before starting anything long, update
`docs/handoff.md` so a brand-new session with zero context can continue.**
Do not wait for the limit message; by then the context to write a good
handoff may already be gone. Update it at every phase boundary, after every
merge that changes what "current" means, and before kicking off any batch of
background agents.

A fool-proof handoff answers, concretely and without this-session shorthand:

1. **Where the tree is.** The branch, the tip commit (hash and subject), and
   whether the working tree is clean. Same for the docs repo.
2. **What is done.** Which todos shipped, which deploys are live (Worker
   version ids, migrations applied), which gates passed on which tree.
3. **What is in flight.** Every unmerged branch with its base commit, what
   it contains, and its last known state. Every running background agent or
   task with: what it was told to build, where it works, its last reported
   step, and the exact message to resume it with. A new session cannot
   SendMessage another session's agents, so also say what to do when they
   cannot be reached: the branches are the durable record; an agent that
   never reports is re-briefed from its brief, not re-invented.
4. **What is next, in order.** The next three concrete actions with the
   exact commands, not "finish the phase". If a step has a trap (a stale
   wrangler on 8787/8788, a worktree cut from the wrong repo, a budget test
   that flakes under load), the trap is written next to the step.
5. **What only this session knew.** Decisions made but not yet recorded,
   defects seen but not yet fixed, numbers measured but not yet written
   down. If it lives only in the conversation, it does not exist; put it in
   the handoff or the proper doc now.

The handoff is append-aware, not append-only: the "current state" section is
**replaced** each time so there is exactly one truth, and anything worth
keeping moves into todos, specs or decisions where it belongs. A handoff
that contradicts the todos is a bug, same as a spec that contradicts code.

This rule binds subagents too: a subagent that cannot finish reports its
exact stopping point and its worktree/branch state in its final message, in
enough detail that a different agent could resume from the report alone.

## Docs and product workflow

`docs/` is the project's planning record. It is **its own git repository, excluded from
this one**: this repo is going open source and the planning record is not. Never add
`docs/` to this repo's index.

Every session, before starting meaningful work, read the active todos in
`docs/todos/01-in-progress/` and the spec each one links. When the user asks for work that
has no spec or todo, create them first; do not plan in chat or in scratch files.

- **Claim work by moving its todo to `docs/todos/01-in-progress/` and pushing the docs
  repo straight away.** That push is the lock between parallel sessions; an unpushed claim
  does not exist. `docs/handoff.md` lists the tracks and the files each one owns.
- Ask the user about every product decision a spec can't settle. Break an approved spec
  into todos before writing code, and check off each task in the commit that implements it.
- When code changes what a spec says, update the spec in the same commit. A spec that
  disagrees with the code is a bug.
- Never mark a todo shipped while any task is unchecked, or while a required test is
  missing, skipped or failing. See **Testing**.
- Record every cross-cutting decision in `docs/specs/0000-decisions.md` with a date and
  the rationale. Append-only: supersede, never edit. A decision recorded only in chat does
  not exist.

### Asking the user: never ask a bare question

A question with no recommendation hands the work back. Three options with no opinion is
worse than one recommendation with its cost named: the user has to reconstruct the research
you already did in order to answer, and the thing they are best placed to judge, whether
the tradeoff is worth it: is the one thing a bare question does not put in front of them.

**Do the research first.** Most apparently-open questions are already settled: by a decision
in `0000-decisions.md` whose consequences nobody traced forward, by a spec in another
directory, by a dependency's actual source, or by what already shipped. Ask only what
research cannot settle, and say what you checked.

**Then try to dissolve the question.** The best outcome is not a well-presented dilemma, it
is discovering the dilemma was false: two options that looked exclusive turn out to be the
same thing serialised differently, or one of them was already decided under another name.
Reach for a question only once the dilemma survives being attacked.

When a question does survive, it carries four things:

1. **A recommended answer**, named as the recommendation. Not a lean, not a slight
   preference: the answer you would ship if nobody replied.
2. **The reasoning, anchored to something already recorded**: a decision, a spec, a
   measurement, a verified fact about a dependency. "It seems cleaner" is not a reason, and
   neither is a general principle with no path to this specific choice.
3. **What each alternative actually costs**, not merely what it is. The reader should be
   able to disagree with you about the cost rather than guess at it.
4. **What the recommendation gives up.** Every real decision loses something. A
   recommendation that appears to lose nothing has not been thought about hard enough.

Keep the question itself short and put the research in the message around it, not buried
inside the options: an option label is not the place to hide a paragraph.

**This rule exists because it was broken.** A session asked whether `group-hover:` and
`peer-*` should stay in the Tailwind subset given that no inspector control names them 
three options, no recommendation, no research. The question was false. A hover state that
changes a descendant is a **variant**, which D-33's variant matrix and D-36's state
switcher already author; `group-hover:` is how that variant *serialises*, not something a
designer ever types. The real question underneath was much narrower, and only visible after
the research the question should have contained.

When the user answers, record it as a decision in `0000-decisions.md` in the same session.
An answer that lives only in chat is an answer nobody can find.

## The six things that are expensive to get wrong

1. **Canvas content is not Rune elements.** The canvas is a single Rune element owning a
   custom GPU draw, with our own node store, layout, culling and instance buffer behind
   it. Editor chrome is a normal Rune app. (`docs/specs/0003-architecture.md`, D-005)
2. **Never write a CSS or JavaScript engine.** We compile a constrained, enumerable
   Tailwind subset and a **declarative-only JSX subset**: no arbitrary expressions, no
   `.map()`, no hooks. **Both subset specs must exist before the editor**
   (`docs/todos/02-up-next/`). (`docs/specs/0004-document-format.md`, D-003, D-019)
3. **CRDT the tree, not the text.** JSX source is what we write at commit time; the
   runtime model is a node tree with stable IDs. Fractional indexing for child order from
   day one. (`docs/specs/0008-collaboration.md`, D-010)
4. **The canvas crate must not depend on `rune`.** Only `rune-layout`, `rune-justify` and
   `rune-motion`, which are Rune-independent. This keeps Rune a swappable shell.
   (`docs/specs/0006-rune.md`, D-006)
5. **Fork Rune as insurance, not as architecture.** The `Compositor` / `El::effect` seam
   already lets us embed our own renderer. Keep any patch set thin. (D-007)
6. **Local and Remote MCP share one identical tool surface.** We are local-first; MCP is
   not a cloud service with a local shim, and never a privileged path around the CRDT.
   (D-020)

## The shape of the code

Four deployables over one Cargo workspace. Full design in
`docs/specs/0014-system-design.md`; every directory restates its own contract in its README.

| App | Language | Target | Owns |
|---|---|---|---|
| `apps/desktop` | Rust | native | the editor; **local MCP** |
| `apps/web` | Rust | Worker + `wasm32` | editor assets (the apex), share pages (`view.`) |
| `apps/auth` | TypeScript | Worker | identity, orgs, OAuth 2.1, MCP authorization |
| `apps/api` | Rust | Worker | documents, DOs, **remote MCP**, Artifacts |

Four rules that are expensive to break:

1. **`crates/doc`, `crates/crdt` and `crates/mcp` compile to three targets**, native,
   browser wasm, Workers wasm. So they are platform-agnostic: no filesystem, no `tokio`,
   no ambient I/O. This is what makes one MCP tool surface a compile-time fact instead of a
   promise (D-020, D-027).
2. **Service bindings for every internal call.** Nothing we control reaches anything else
   we control over the public internet. Public HTTPS is only for a browser, the desktop
   app, or an agent harness (D-031).
3. **Auth issues, Rust verifies.** `apps/auth` owns identity tables and every token;
   `apps/api` owns product tables and never issues. Neither writes the other's tables
   (D-027, D-028).
4. **`apps/auth` is the only JavaScript package**, and there is no JS monorepo tooling for
   one package. A second JS package is a decision, not a convenience (D-028).

Apps are thin shells. An app accumulating logic belongs in `crates/`.

## What v1 is not (D-024)

Two things look obvious to design and are explicitly **out** of the first version. Read
`docs/specs/0000-decisions.md` D-024 before adding either back.

1. **No in-app agent chat.** Nobody types a prompt into our UI. The user's agent lives in
   Claude Code, Cursor or another harness and reaches us over MCP. No prompt box, no send
   button, no conversation thread, no "let an agent build it" affordance. What ships is
   the MCP surface itself plus a connection indicator.
2. **No git interface. `main` only.** No branch switcher, no branch chips, no commit
   composer, no history, no visual diff, no merge resolution. Artifacts still stores the
   file as a git repo and every change is still a commit: we just never show it.
   Branching and diff land in v2, complete, as the thing that gets us ahead of Figma. A
   thin version now spends that surprise for nothing.

**v1 is judged on one question: can a designer build a robust, beautiful interface by hand
in this tool?** Everything else is the agent's job, delivered through MCP.

## Re-verify Rune

Everything in `docs/specs/0006-rune.md` was verified against the source tree, most
recently on **2026-12-23** at the pinned rev, and Rune runs 250–800 commits a day. Facts
decay fast. Re-verify before relying on any of them, and trust Rune's code over Rune's
docs: its `ARCHITECTURE.md` still references dependencies that were removed.
`docs/shipped/0006-rune-verified.md` records what was checked and how.

Two things that cost time here and are not in Rune's docs: `rune::run` resolves to the
**full runtime** (its default features), which is why `AppSpec::scenes` and
`AppSpec::on_key` work at all: the lean `flat-core` runner silently discards both. And
`El::wrap()` is *text* wrapping; a wrapping row or column wants `flex_wrap()`.

## Targets vs measurements

Numbers in these docs are **budgets to design against** unless explicitly labelled as
measured. Never restate a target as a measurement.

Two more rules the performance work depends on:

- **Two render paths stay separate.** The fast path (LOD, approximations) must never
  silently converge with the exact path (export, CI pixel-diff against real Chrome).
- **Measure input-to-photon latency, not FPS.** That is where the native advantage lives.

## Testing: no feature is complete without it

**No feature is complete until its tests are written, run, and passing.** Not "mostly
working", not "tested manually", not "tests to follow". A feature whose tests do not exist
is not a feature, and a todo with an unchecked test task is not finished.

Three of our layers have a test that *is* the deliverable rather than a check on it. Those
are called out below.

### What each layer needs

| Layer | Tests |
|---|---|
| `crates/doc` | Unit tests per rule in the subset. **A round-trip property test**: parse → serialise → parse must be identical. Fuzz the parser: malformed input errors, never panics |
| `crates/crdt` | **The convergence property test** (D-035): random concurrent op orderings must converge to the same document. This gates everything else in the crate |
| `crates/mcp` | **One suite, run twice**: the same tests against the local transport and the remote one. That is how D-020's "byte-identical surface" becomes verified rather than asserted |
| `crates/canvas` | Golden-image tests on the **exact** path, pixel-diffed against real Chrome through Browser Rendering. The fast path is tested for behaviour, never for pixels |
| `crates/ui` | Headless render to PNG, plus element-tree assertions: Rune supports both, so a component test is cheap |
| `crates/sync` | Offline queue, reconnect and merge, including the conflict case. Offline is normal operation and must be tested as such |
| `apps/api` | Integration against **real** Postgres and a **real** Durable Object |
| `apps/auth` | Integration against real Postgres. The OAuth 2.1 flow end to end, including a real agent harness completing MCP authorization |
| `apps/desktop`, `apps/web` | End-to-end with scripted input through Rune's headless driver, covering one important failure or recovery path, not just the happy one |

### Green on your machine is not green

**CI runs on Linux. Your laptop is a Mac. A gate you ran here is evidence about
here, and nothing else.** This is not a theoretical distinction, four separate
failures reached CI in one session because they were checked on macOS and only
break on Linux:

| what broke | why macOS said it was fine |
|---|---|
| the keychain round trip | macOS always has a Keychain; a runner has no Secret Service |
| the goldens | macOS has a GPU; a runner needs lavapipe installed |
| `use super::*` left unused by a Linux-only `cfg` | on macOS the test exists, so the import is used |
| a clippy `single_element_loop` | never run with the right exit check, see below |

Each one cost a push, a wait, and a read to learn a single fact. **Do not use
CI as your test loop.**

- **`just ci-linux` before you push**, for anything touching CI config, `cfg`
  attributes, platform code, or a dependency. It runs the gates in a container
  that mirrors `.github/workflows/ci.yml`: same toolchain and system
  libraries, lavapipe for the goldens' Vulkan device, real Chrome for their
  pixel diff, a Postgres sidecar for `crates/store`. First run is slow; the
  cargo cache is a volume, so the rest are not.
- **Run both.** `just ci` on the Mac and `just ci-linux` in the container. A
  change can break either, and the two do not substitute for one another.
- **Fix, verify, *then* open the PR.** Not push-and-see. A PR opened before the
  gates pass makes CI the loop again, and every iteration costs a round trip
  rather than a minute.

### Check the exit code, not the output

**`cmd | tail -2 && echo "clean"` reports `tail`'s exit status, which is always
zero.** That line printed "clippy clean" through a clippy that was exiting 101,
and the lint reached CI. A pipeline's status is its *last* stage unless you ask
for otherwise.

```sh
cmd >/dev/null 2>&1; echo "exit=$?"        # the status, unambiguously
set -o pipefail                            # or make the pipeline tell the truth
```

The same trap, one layer out: `2>/dev/null >&2` sends *both* streams to
`/dev/null`, because redirections apply left to right. `just dev-up` hid its own
log that way for three CI runs. `cargo xtask check` guards that one.

**And the trap that actually lands bad commits: `gates; echo $?; git commit`.**
A shell block that runs the gates, echoes their status, then commits
*unconditionally* does not read that status, so a red gate commits anyway.
This happened twice in one session: once the 800-line cap, once a failing
scene-count test, each costing a follow-up "fix what the last commit broke"
commit. **Run the gates and read the result, then commit in a separate
step**, or chain on the real exit codes:

```sh
cargo test --workspace && cargo xtask check && git commit -m "..."
```

Never `;` between a gate and a commit.

### Rules

- **Do not mark a todo complete, claim a feature works, or make a completion commit** while
  a required test is missing, skipped, or failing.
- **`just ci` must be green before you say done**, and `just ci-linux` too for
  anything in the table above. Read the output *and* the exit code; do not infer
  from a command exiting quietly.
- **Skip a test only when no environment can run it.** If one job can be given
  what it needs, give it to exactly one job and keep the test out of the others 
  `goldens` has a GPU and runs nowhere else. A genuine skip (the Linux Secret
  Service needs a GUI prompt to create a keyring) must be paired with a job that
  *does* run it and an assertion that it ran, or the coverage is gone and every
  gate stays green.
- **A test category may be omitted only when it is technically inapplicable**, and the
  specific reason goes in the todo *before* implementation. Scope, time, and "I tested it
  by hand" are not reasons.
- **Do not fake the thing that is the product.** `docker/compose.yml` runs real Postgres and
  `wrangler` runs a real Durable Object, so neither gets mocked. A mocked DO proves nothing
  about the system we are shipping.
- **The portable crates are tested on every target they claim.** `doc`, `crdt` and `mcp`
  compile to native, browser wasm and Workers wasm, so their tests run there too 
  otherwise the three-target rule only proves they compile, not that they behave the same.
- **Performance budgets are assertions, not notes.** Input-to-photon regressions fail the
  build like any other bug (`docs/specs/0005-canvas-renderer.md`). Numbers recorded from a
  test run are **measurements**; label them as such and never restate a budget as one.
- **No test-only branches in production code.** If a test needs a seam, the seam is a real
  injected dependency, not an `if cfg!(test)`.
- **A bug fix starts with the failing test.** Write it, watch it fail, then fix it. A fix
  without a regression test is an invitation to fix it again.
- Unit tests live beside the code in `#[cfg(test)]`; integration tests live in the crate's
  `tests/`. The 800-line cap applies to test files too, split by concern.

### What a green suite does not prove

`just ci` passing means the code does what the tests say. It does not mean the screen looks
right, and our own history says that is the failure mode that actually bites us, see
**Quality control** below. Both gates apply: the tests pass *and* someone looked at it.

## Quality control, design work

**A tool call returning success is not evidence the work is right.** Three defects shipped
in the Paper file because the write succeeded and nobody looked: an icon baked to black, a
swapped chip mistaken for artwork, and a whole icon set left mid-grey. All three were
visible in two seconds of looking. None were caught by the tool result.

Before reporting *anything* done:

1. **Look at it rendered.** Screenshot every region you touched. For anything icon-sized,
   screenshot at `scale: 2`: a black icon on a dark panel reads as a merely dark icon at
   1x and passes a glance. It is unmistakable at 2x.
2. **Compare against the thing it should match.** When reusing an existing control, open
   the original with `get_jsx` and match glyph, size, stroke weight and colour token. Never
   redraw it from memory, and never substitute a similar-looking icon.
3. **One defect means a class of defects.** Having found one, search the whole file for the
   pattern before moving on. `docs/tools/paper-lightpass/qc.sh` does this for black-baked
   paint; extend it rather than spot-checking.
4. **Re-take a screenshot that looks wrong.** Paper serves cached tiles, a full-artboard
   capture can lag a batch of edits by one generation. Rendering the node on its own is the
   tiebreaker; `get_computed_styles` settles it outright.
5. **Check the frame before you trust what is inside it.** Looking is not enough on its
   own: 128 native captures were reviewed and reported correct while every one of them was
   rendered in a 1200×760 window against artboards drawn at 1440×900. Fixed-width rails do
   not shrink, so that window produced a *different layout* rather than a smaller one 
   each image was a faithful picture of something that does not exist. Confirm the size,
   theme and scale a capture was taken at **against the spec**, not against what looks
   plausible.

6. **Put a reference in the frame, or assert the value.** Looking catches a *missing*
   thing; it cannot catch a *wrong* one. The canvas shader de-gammaed every fill for a
   week (`#2563EB` reached the screen as `#0420D5`) with passing tests and a
   human-reviewed screenshot of that exact canvas. The reviewer saw blue rounded rects,
   which is what they expected. It was caught only when a capture happened to put Rune's
   own pixel-exact chrome beside our fill in one image. A screenshot with nothing
   known-good in it is evidence that something is there and no evidence that it is right.

7. **The thing that makes a defect invisible is usually the act of looking at it.** Ask
   two questions before trusting a green check.

   **What does the measurement supply that production does not?** The browser shell
   shipped a comment saying *"a document that only updates when you touch it is not a
   collaborative one"*, and was exactly that. Two-tab screenshots could not catch it,
   because **taking the screenshot was the input that drained the tab**. The same week, a
   test double used `break` where the code it doubled used `?`, so its closed-socket test
   passed throughout a bug in that path.

   **Is the measurement looking at the thing you just changed?** A stale asset, a cached
   build, a binary that did not relink, an edit that matched nothing: all present as *"my
   change did nothing"* and send you back to code that was never the problem. **The edit
   that matched nothing is the worst**, because the others leave the old artifact
   somewhere you can look at and that one leaves a file identical to the one you meant to
   write: an empty diff is indistinguishable from "no change was needed".

   **So prove the apparatus is pointed at it**: a timestamp, a hash, a deliberately wrong
   value you expect to watch fail, and **for a split or a move, the test count is the
   hash**, since a suite that is smaller than it was still reports `ok`. **A green gate
   proves something only about the content it ran on**, which takes three checks and not
   one: the tree is clean, the SHA matches the remote, and the run started *after* the
   last commit. A clean `git status` answers only the first. What this buys is not
   catching the bug; it is not spending twenty minutes doubting correct code.

**Where this leaves the rule.** Rules 1 to 4 all assume the thing in front of you is the
thing you meant to look at, and rule 5 is the one that fails silently when it is not. So
prefer a scripted comparison to a careful one wherever a reference exists: a pixel diff
against the artboard, an assertion on the capture's dimensions, a guardrail. Reviewing
harder does not catch a wrong frame, because a wrong frame looks fine.

### Paper traps that have already cost time

| Trap | Rule |
|---|---|
| `currentColor` in an SVG written on its own (`write_jsx` `replace` on the `<svg>`) has no parent `color` to resolve against: Paper bakes it to `#000000` | Write an explicit token: `stroke="var(--color-text)"`. Only rely on `currentColor` when the parent carrying `color` is in the *same* `write_jsx` call |
| `find_nodes` silently caps at **200** results | Always compare `total` against `count`; re-query per value when they differ |
| Concise arrow bodies `=> (` fail to parse | Use `=> { return (...); }` |
| macOS `grep` has no `-P` | Use `awk` |
| `get_basic_info` returns artboards in arbitrary order; sorting by `worldX` is a no-op inside a column | Pair dark↔light twins **by name**, never by list position. Doing it by position mislabelled two screens |
| `write_jsx` accepts `left="690"` and silently drops it | Always give a unit: `690px` |
| `create_artboard` wants `width`/`height` as strings inside `styles`, and ignores `left`/`top` entirely | Create, then position with `update_styles` |
| Absolute overlays inside `Canvas` are measured from the canvas box, not the artboard | At standard chrome the canvas origin is `(240, 36)` and the box is `936 × 864` |
| No clipping primitive works: `clipPath` polygons render as their bounds, SVG `<defs>`/`<clipPath>` are dropped, and `position: absolute` is rewritten to `relative` on overlays | Compose split or angled surfaces out of real sibling boxes instead |
| Artboard-level CSS custom-property overrides do **not** cascade | Recolour per node |

### Rune traps that have already cost time

Every one of these **compiles, exits 0, and is wrong**. None were caught by a tool result;
all were caught by looking at the render.

| Trap | Rule |
|---|---|
| `El::wrap()` is **text** wrapping. On a `row()` of items it compiles, does nothing, and the overflow runs off-screen: F-3 showed 14 of 54 icons and D-23 showed 5 of 12 frames | Use `.flex_wrap()` for a wrapping row or column. Keep `.wrap()` for `text()` only |
| The headless flag is `--scene <key> --snap <path>`. `--out` is a frames **directory**: `--snap --scene k --out shot.png` exits 0 and creates a *directory* named `shot.png` | Check that the file exists and that the images differ: `md5 -q *.png \| sort -u \| wc -l` should equal the scene count |
| Artwork ink `#161618` is within a shade of the dark canvas, so an unbordered artwork plate has no edge and the page reads as bars floating on nothing | Use `ui::chrome::artwork_plate`, never a bare literal fill. The fill is literal because artwork does not flip; the *edge* comes from the palette because it is chrome |
| `radius` is uniform and there is no clip builder, so two rounded rects cannot make a hard seam: the upper one's corners let the lower one show through | Split at a radius small enough that the seam is a hairline, or redraw the shape |
| A scene table of non-capturing `fn` pointers cannot be built in a loop | Generate it with a macro over `(index, key)` literals, and test that scene *n* really selects screen *n* |
| **A `Compositor` owns the whole frame.** Return early from `render` without drawing and you get *nothing*: not your content, not Rune's chrome. The window comes up solid magenta and `--snap` waits forever for a frame that never arrives | Every exit path calls `f.draw_ui()`. The common case is a screen with no custom content in it, so this is the normal path, not the error path |
| `f.prepare_ui()` must be called before `f.ui.draw_with(..)`. Without it the pass draws nothing and **no effect hook fires**, silently | Call `prepare_ui`, then `draw_with` with `f.rt.clear_color()`: not a hardcoded clear |
| `register_wgsl_compiler()` is a **`rune`** function, so a crate that may not depend on `rune` (D-006) cannot register its own shaders. `App::compositor()` calls it, which hides the problem until a headless test builds a compositor directly | Call it in the app-side adapter before building any pipeline |
| **`tooling` is not a default feature of `rune`.** Without it `--snap`, `--scene`, `--trace`, `--script` and `--window-script` are all accepted and silently do nothing: the app just opens a window, so the screenshot rule and the latency harness both had no floor under them | The workspace enables `features = ["tooling"]`. If a tooling flag seems ignored, check that first |
| A presented rect is in **points**; `Frame::size` is in **device pixels**. Mixing them draws the canvas into a fraction of its slot and reads as a layout bug | Convert with the scale before building a `Placement`: everything in it is pixels |
| `App::compositor()` takes the compositor **by value and returns no handle**, so no handler can reach it | Keep the state the compositor needs in app state and read it through `f.rt.state`; that is also what makes a viewport change a `Tx::live_only()` change |
| **Two shown `text_input`s bound to one `TextEdit` focus neither.** Both claim the model's focus through the `focused` flag, and Rune resolves the tie by giving the keyboard to no one: each field draws, one even shows a caret, and every keystroke falls through to `on_key`. The rename header did this and typing went nowhere | One live input per model. A second surface showing the same edit draws `edit.text` as a label; `check_inputs_are_bound` cannot catch this one, but `renaming_mounts_exactly_one_field` shows the test shape: walk the view and count elements keyed `input` |
| **A native menu key equivalent eats the chord app-wide.** macOS dispatches a menu key before the window's key handler, so a chord that is also a `MenuItem` never reaches `on_key` on *any* screen, including the screens whose own binding for it lives there. `⌘F` opened nothing on the dashboard for exactly this reason, while headless tests, which drive `on_key` directly, stayed green | The menu action is the only handler that sees the chord everywhere, so it must route by screen itself (see `Edit::Find` in `run_edit`). Never give a menu item a key equivalent whose behaviour differs by place and handle the difference in `chords()` |


## Writing: never an em-dash

**No em-dash, anywhere.** Not in the interface, not in a doc, not in a commit
message, not in a comment. Use a colon when the second half explains the
first, a semicolon when two clauses are equal, brackets for an aside, and a
full stop when it is really two sentences. If none of those fit, the sentence
is doing too much and wants rewriting rather than punctuating.

The reason is plain: it is the clearest tell that a machine wrote the text,
and we are a design tool whose voice is the product. A dash is also the lazy
join, and the rewrite it forces is almost always the better sentence.

`cargo xtask check` fails on an em-dash inside a string literal in
`apps/desktop`, `crates/ui` or `crates/client`, which is everything a person
reads. Comments are on the honour system, and **the rule covers them too**.
There is a backlog of older ones; do not add more.

The same goes for the dash as a *glyph*. An inspector row with no value says
"Not set", not a long dash: the word is what the blank means, and a glyph
leaves the reader to infer it.

## Design

- **The design file is the source of truth for screens**, not a screenshot in a doc. It is
  the Paper file **Fresh** (`01MAF9NR5FA5ZFV80RWX55VNGR`). Confirm with `get_basic_info`
  that it is the active file before writing anything.
- **Copy the Paper design. Never invent one.** Before building or changing anything a
  person sees, find its artboard in the Paper file and copy it: `find_nodes` or the page
  list to locate it, `get_jsx` and `get_computed_styles` for the exact structure, spacing,
  type and colour, `get_screenshot` only to verify the result. Every editor surface is
  already designed there, dark and light, named by its screen id (`D-51 · Share modal`).
  If you cannot find an artboard for what you are about to build, **stop and ask**: the
  answer is a pointer to the artboard or a request to design one first, never "make
  something up". A surface built from memory of the design, from the in-repo static
  renders, or from taste, is a defect even when it looks plausible: the static screens in
  `apps/desktop/src/screens/` are ports *of* the Paper artboards, not sources, and they
  drift. This rule exists because a session shipped a share dialog it composed from
  scratch while `D-51 · Share modal` sat fully designed on the Collaboration page.
- **All icons come from IconMCP.** Never hand-draw an SVG, use another icon library, or
  use emoji or text glyphs. One icon per meaning, registered in the foundations record.
  If nothing fits, ask the user.
- **Tailwind never appears in the editor UI** (D-022). It is the serialisation, not the
  interface. The Design panel matches Figma 1:1: designers read `16`, not `p-4`.
- **Artwork does not follow the app theme.** The user's design inside the canvas stays as
  they drew it when the editor switches between light and dark.
- Every screen is designed in **both dark and light**, paired by name.

## Commits, two repositories

**This checkout contains two independent git repositories.** `canvas/` is the app repo,
going open source. `canvas/docs/` is the private planning record, excluded from it via
`.gitignore`. They have separate histories and are committed separately, always.

```sh
git -C .    status      # the app
git -C docs status      # the planning record
```

- **Commit as you go.** One focused commit per logical change, staged file by file. Do not
  batch a session's work into one commit at the end, and do not wait to be asked.
- **A change that touches both repos is two commits**, one in each. Make them in the same
  session so they do not drift: a spec update and the code it describes land together
  even though they cannot share a commit.
- **Never `git add` from the repo root expecting docs to come with it.** It is ignored by
  design. If a doc changed, `cd docs` and commit it there.
- **Push the docs repo after every commit to it**: `git -C docs push`. It is the planning
  record, it has no pull-request flow, and an unpushed commit is a decision that exists on
  one machine. The app repo is the opposite: do not push it unless asked.
  Its remote is `appsinc/canvas-docs`, **private**, and it stays private.
- When code changes what a spec says, update the spec: a spec that disagrees with the
  code is a bug. That is a docs-repo commit, made alongside the app-repo one.
- Conventional Commits: `feat(canvas): add instance buffer culling`. Imperative,
  lowercase, no trailing period; body wrapped at 72 columns. Use `docs:` for commits in
  the docs repo.
- Do not push unless asked. Do not skip hooks or amend a pushed commit.

### Pull requests

- **A pull request that changes anything visible ships screenshots.** Before and after,
  in **both themes**, for every screen it touches. Our E2E harness renders headless to
  PNG, so this is a command, not a chore: if it is hard, that is a gap in the harness
  worth fixing rather than skipping.
- **When a screen has a design, put the Paper artboard beside it.** The artboard is the
  source of truth (`docs/specs/0013-design-conventions.md`), and a side-by-side is the only
  honest way to show a reviewer whether the port is faithful. Use `scale: 2` for anything
  icon-sized: a black icon on a dark panel reads as merely dark at 1x.
- A change that only moves pixels still needs them. "Minor visual tweak" is exactly the
  kind of change that ships a regression nobody looked at.
- Say what the screenshots do **not** cover: a state you could not reach, a platform you
  could not run. An unstated gap reads as "verified".
- Include the result of `just ci`, and name any test that is expected to fail and why.
- A spike or an investigation PR says what was learned and what it changes, even when the
  answer is "this does not work": a negative result is the deliverable, not a failure.

**In a worktree:** `docs/` is gitignored here and is its own repository, so a worktree gets
none of it. `just worktree <branch>` symlinks it back. Every worktree therefore shares
**one** docs checkout, so a docs commit from a worktree lands on the docs repo's single
branch, which is what we want: one planning record, never a divergent copy per branch.
- Check a review bot's comment against the code before acting on it. When it's right, fix
  it; when it's wrong, reply with why instead of changing the code to please it.

## Out of scope, permanently

Native iOS/Android design, print, illustration/icon authoring, whiteboarding, slides, site
publishing, marketing templating. We are the design tool for **web product teams**, not a
Figma replacement. (`docs/specs/0001-product.md`, D-004)

## What NOT to do

- Do not say a screen is done while something it lets a person do has no MCP tool.
- Do not return a whole tree where an id would do: a tool result is spent from the
  agent's context, not ours.
- Do not say a feature is done while a test is missing, skipped or failing.
- Do not add a test-only branch to production code to make a test pass.
- Do not mock Postgres or a Durable Object: `docker/compose.yml` and `wrangler` run the
  real thing.
- Do not add `docs/` to this repo's index, or move a planning doc into this repo.
- Do not create planning, analysis or summary documents outside the `docs/` workflow.
- Do not write an em-dash. See **Writing** above.
- Do not commit anything in `.gitignore`.
- Do not skip hooks (`--no-verify`) or amend commits that have been pushed.
