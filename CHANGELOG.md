# Changelog

## 0.1.9-pre.1 — 2026-12-29

### Added

- **live** — the dashboard is real-time (D-098)
- **agent** — hand the agent a prompt, not six half-recipes
- **desktop** — a real Settings screen, with the keyboard behind ⌘/
- **auth** — the team and billing a token-holding client can drive
- **api** — remote MCP serves the workspace too, and the desktop pages
- **mcp** — the workspace half of the surface, and local MCP serving it
- **desktop** — open a row's menu from its "..." button
- **desktop** — the dashboard stops shouting
- **desktop** — the dashboard draws a fold, so a change is instant
- **desktop** — the rail Figma users expect, and the menus they reach for
- **desktop** — sorting, shared-with, and one presence palette
- **desktop** — port the dashboard from the artboard, and wire every control
- **xtask** — fail the build when two store calls share a connection
- **desktop** — scenes for the dashboard's new states, and two fixes
- **desktop** — sign-in lands on the dashboard, and every control works
- **desktop** — the dashboard's actions, on one task channel
- **desktop** — come forward after sign-in, and stop registering per launch
- **auth** — one access token per workspace (D-089)
- **api** — rename, move, delete, restore and search for the dashboard
- **ui** — a danger emphasis, for the one action to not take by accident
- **store** — search, the trash, and project rename and delete
- **ui** — the accent becomes ink, not a hue

### Fixed

- **team** — a section that has not loaded stops claiming you lack permission
- **auth** — no transactional email has ever worked in production
- **settings** — the shortcuts dialog had no height
- **team** — one vocabulary for roles, and a field that accepts text
- **desktop** — keep the rail's foot on screen, and lighten the header
- **desktop** — retire an optimistic change when the snapshot catches up
- **desktop** — the dialogs had drawings where their inputs should be
- **api** — scope the connection to the query, and log what Postgres said
- **api** — keep the live management suite out of `just test`
- **store** — bind every query to the unnamed prepared statement
- **auth** — agent sign-in with GitHub or Google no longer strands the agent
- **ui** — the micro style landed under another function's doc comment
- **ci** — a test file nobody names runs nowhere, and still reports ok
- **auth** — flip a signature byte that matters
- **store** — keep start_workspace above the test module
- **api** — one connection per query, which unbreaks ten routes
- **store** — delete a project and first-run creation are each one statement
- **desktop** — a failed landing lands on the dashboard, not a stranger's document
- **desktop** — a headless capture must never read the keychain
- **desktop** — name the resource, or the server hands back a token the API refuses
- **justfile** — relaunch the app instead of activating the old one
- **api** — name validation returns a message, not a Response
- **ui** — three alignment icons were shipping a JSON error string
- **web** — guard presence hues against select, not a deleted accent
- **desktop** — agent purple is the agent's alone, not a component's
## 0.1.8-pre.1 — 2026-12-27

### Added

- **desktop** — let the file grid use the window it is given
- **desktop** — sign-in lands in a file, and a dashboard that is real
- **sync** — a native websocket transport for the desktop
- **api** — a landing endpoint that makes the first project and file
- **auth** — serve the names behind a token's ids
- **ids** — name a new file instead of calling it Untitled

### Fixed

- **desktop** — a custom scene captured the sign-in screen, not its own

### Changed

- **client** — one connection state machine for both shells
## 0.1.7-pre.1 — 2026-12-26

### Fixed

- **sync** — settle on delivery, not on silence
- **xtask** — one list of own-suite crates, and make clippy pass
- **platform** — exclude the keychain tests at the module, not the test
- **platform** — Linux reports a missing secret as a storage failure
- **ci** — leave the GPU suite to the job that has a GPU
## 0.1.5-pre.1 — 2026-12-26

### Performance

- **ci** — run the tests a change can have broken, not all of them
## 0.1.4-pre.1 — 2026-12-26

### Fixed

- **app** — put the icon on Apple's grid instead of full-bleed
- **doc** — derive canonical order from the cascade, not a pointer

### Performance

- **ci** — per-job cache keys, and no debug info to carry
## 0.1.3-pre.1 — 2026-12-26

### Fixed

- **ci** — cache cargo's install record with the worker-build binary
## 0.1.2-pre.1 — 2026-12-26

### Fixed

- **ci** — scope mold to the host triple, not every target
- **ci** — give the live job the wasm target and a cached worker-build
- **ci** — stop the dev-up diagnostic discarding its own log

### Performance

- **ci** — stop fmt poisoning the shared build cache
## 0.1.1-pre.1 — 2026-12-26

### Fixed

- **ci** — grant the paths filter permission to read the pull request
- **api** — the live tests leave the default workspace suite

### Performance

- **ci** — run the gates in parallel, and cache what was never cached
## 0.1.0-pre.1 — 2026-12-26

### Added

- **release** — compute the next version from the commit log
- **dmg** — a styled disk image with the Applications alias
- **web** — share pages and the editor shell carry the mark
- **auth** — the OAuth pages are Fresh, not a purple form
- **tokens** — the brand accent is emerald, not blue
- **desktop** — play the splash at launch, and land it on D-01
- **splash** — the Fresh mark draws itself at launch
- **desktop** — follow the system appearance, and change when it does
- **d01** — draw the first screen as a selected frame
- **auth** — offer GitHub, Google and a password on the sign-in screen
- **d01** — raise the type scale, lead with the mark, require an account
- **d01** — the login screen signs you in
- **auth** — the desktop's OAuth 2.1 + PKCE sign-in, against production
- **platform** — a credential store behind the cfg seam
- **email** — send from hello@, reply to support@
- **deploy** — move to freshdesign.ai, editor to app., apex to marketing
- **goldens** — an example that writes the images a reviewer wants
- **goldens** — the exact canvas path, pixel-diffed against real Chrome
- a local stack that runs, and apps/api's first tests — which found two bugs
- **web** — live cursors — D-47 against a real connection
- **desktop** — D-19's variant panel, and a swap the canvas shows
- **sync** — presence — who else is in the file, and where their pointer is
- **client** — components in the document, variants on instances
- **api** — rate limit remote MCP, and a guardrail keeping local uncounted
- **desktop** — local MCP over stdio and localhost HTTP
- **auth** — let an unmodified agent harness complete OAuth 2.1
- **desktop** — a mode switch the canvas obeys, and D-27 on real variables
- **web** — the browser editor opens a live document
- **sync** — a real socket, a queue without a document, and the room contract
- **client** — the theme is a node, and paint resolves through the mode
- **doc** — resolve a class list against the variants in force
- **desktop** — the inspector drives Auto Layout, and the canvas reflows
- **ui** — a field row that can carry focus
- **web** — open a document and render it in the browser
- **client** — solve Auto Layout over rune-layout
- **api** — remote MCP — the same surface, now over the network
- **doc** — read and write Auto Layout as the class string
- **desktop** — select, edit and undo against the live document
- **desktop** — draw D-16 from a real document instead of a fixture
- **ui** — give a layer row the kind it is drawing
- **client** — flatten the document into layer-tree rows
- **site** — render share pages from the document
- **mcp** — the tool surface, defined once
- rename the product to Fresh, on fresh.new
- **client** — the editing loop — state, commands, selection, history
- **sync** — the client half of collaboration
- **auth** — the token a browser can actually get
- **canvas** — measure input to photon, and refuse to guess it
- **doc** — component expansion, and the file fidelity it needed first
- **api** — the document surface finished — real CRDT in the room, real file row
- **canvas** — measure what an interaction costs, and assert the budgets
- **doc** — parse jsx to a node tree and back
- **api** — prefixed UUIDv7 ids, and a share token that is not an id
- **canvas** — draw our own instances inside rune's pass
- **api** — the document surface, and the guardrail that keeps the halves apart
- **auth** — serve the email logo from the canvas-cdn r2 bucket
- **auth** — build all eighteen email templates on react email + tailwind
- **api** — verify what auth issued, and split the capability matrix
- **doc** — compile the tailwind subset
- **auth** — seat sync on every membership change, invitations, and CI
- **auth** — generate the schema instead of guessing it, and test all of it
- **auth** — workspaces, the four roles, Stripe seats, and the four emails
- **auth** — migrations, environment contract, and dev Postgres that starts
- **desktop** — render the designed screens natively
- **ui** — icons and the first component primitives
- **crdt** — last-writer-wins with fractional indexing
- **ui** — generate design tokens from the paper export
- **desktop** — pin rune and render our first window
- add the rust crates, app shells and xtask guardrails

### Fixed

- **dmg** — mount where Finder can see it, and ship the layout
- **ci** — install the Linux system libraries before cargo runs
- **desktop** — the Dock shows Fresh and its icon, not a blank 'desktop'
- **xtask** — resolve the repo root when the task runs, not when it builds
- **email** — every transactional email was branded Canvas
- **scenes** — a gallery capture renders its screen, not D-01
- **site** — the share page's title size follows the raised scale
- **ui** — put the raised type scale in tokens.css, not its output
- **auth** — send an origin on every request we build for better-auth
- **desktop** — sign the dev build so the Keychain stops asking
- **auth** — let a per-request pool release its connection
- **d01** — offer the offline path, and a route to create an account
- **dev** — keep the local stack on localhost, and seed every required var
- **billing** — call handleStripeEvent from the plugin's onEvent hook
- **auth** — close the hyperdrive array before routes
- **doc** — export TEXT_TAG, which three call sites already use
- **web,sync** — the socket wakes the host, so a tab nobody touches stays live
- **api** — let DocRoom compile against the presence messages
- **sync** — keep the example off wasm32, and close a socket before replacing it
- **web** — name the room without the browser's trailing slash
- **sync** — send a queued op once, not on every frame
- **web** — make the boot message readable
- **client** — Fill lowers per axis, and the artboard anchors the root
- **canvas** — the sRGB branches were the wrong way round
- drop the duplicate workspace dependency on doc
- carry the rename into the three PRs merged after this branch
- the `app.` subdomain is gone from prose too, not just from URLs
- **desktop** — enable rune's tooling feature, and draw the canvas in pixels
- **desktop** — capture each screen at the size it was designed at
- **desktop** — a compositor must draw the ui on every path
- **ui** — assert token invariants at compile time
- ignore docs/ in worktrees too
- make xtask pass fmt and clippy at deny-warnings

### Changed

- **ui** — on-accent comes from the palette, and the knob does not
- **desktop** — split the shell's tests out at the 800-line cap
- **bindings** — prefix every cloudflare binding with FRESH_
- **web** — split live.rs, which outgrew the 800-line cap
- **sync** — the integration tests use the one room, not their own
Every released version, newest first.

**Generated — do not hand-edit.** `cargo xtask release` writes this from the
Conventional Commit messages between one tag and the next, and the release
workflow regenerates it on every publish. To change what appears here, write a
better commit message; an edit made directly to this file is overwritten by the
next release and loses the only record of why it was made.

Everything below `1.0.0` is published as a GitHub **prerelease** and carries a
`-pre.N` suffix. See `docs/specs/0000-decisions.md` for the versioning rules.
