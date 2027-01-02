# Changelog

## 0.1.13-pre.1 — 2027-01-01

### Added

- **desktop** — add live Vector tools, Motion keyframe timeline, and showcase scenes
- **mcp** — add client vector/motion helpers, hex fill fix, and 5 MCP tools
- **canvas** — add GPU vector triangle mesh pass with shader fill and scissor support
- **motion** — add portable motion crate with keyframe tracks, springs, and animation export
- **vector** — add portable vector crate with Bezier paths, tessellator, strokes, and Booleans
## 0.1.12-pre.1 — 2027-01-01

### Added

- **desktop** — add multi-mode editor shell with live Shaders, Photo, and Code panels
- **mcp** — add client creative commands and 7 local/remote MCP tools
- **canvas** — add sparse GPU shader fill and non-destructive photo grading passes
- **codegen** — add portable multi-target codegen crate for React, HTML/CSS, SwiftUI, DTCG, WGSL
- **photo** — add portable photo crate with non-destructive GPU grading and histogram
- **shaders** — add portable shaders crate with 12 WGSL presets and uniform packer
## 0.1.11-pre.1 — 2027-01-01

### Added

- **desktop** — wire presentation hotspots, Alt-measure redlines, Figma chords, and live onboarding
- **desktop** — persist crash-recovery op journal with SIGKILL proof
- **web** — add interactive prototype presentation mode
- **share** — emit multi-frame prototype payloads with trusted CRDT node IDs
- **desktop** — add Prototype tab, noodles, presentation, onboarding, and parity
- **site** — add declarative Play mode with hash-pinned CSP for prototypes
- **mcp** — add prototyping, token export, and a11y tools
- **client** — add prototype navigation graph, session, and token export
- **doc** — add prototyping interaction grammar and WCAG AA a11y checks
## 0.1.10-pre.1 — 2027-01-01

### Added

- **desktop** — wire Paper and Figma import UI, report, and live scenes
- **mcp** — register convert_to_auto_layout and add import_figma
- **import** — fix Figma mapper defects, wire autolayout plan, add fixtures
- **client** — apply a Paper import through the editing loop
- **mcp** — import_paper and import_report, one surface for both hands
- **client** — plan to command, and the re-solve fidelity pins
- **import** — the Paper importer, every class accounted for
- **client** — Command::Restructure, one undo step for compound writes
- **doc** — infer auto layout from absolute boxes (0047)
- **import** — the report every importer feeds (Phase F spine)
- **desktop** — the scale photon scene, and a refusal that names the rev
- **editor** — the scale tool, on K, writing lengths as classes
- **editor** — tidy up and distribute spacing on a free selection
- **editor** — copy and paste properties, on the alt chords
- **editor** — the inspector's Layout grid section
- **mcp** — select_same answers the menu's question as ids
- **canvas** — a deterministic 10k-layer file, benched against the budgets
- **editor** — the Grid segment, its section, and the grid child's row
- **editor** — rulers, draggable guides, pixel grid, frame labels
- **editor** — select same, from the context menu
- **editor** — inspector writes apply across the whole selection
- **client** — the grid writes, through the one Change pipe
- **client** — lower grid layout to the engine's css-grid solver
- **client** — a multi-node set lands as one undo step
- **doc** — grid layout's value layer reads out of the class string
- **doc** — guides and layout grids as chrome props (D-103)
- **editor** — the export carries the atlas, and twice is identical
- **mcp** — paste_svg, the clipboard paste an agent can call (D-020)
- **desktop** — the status bar reports uploads still owed
- **editor** — svg nodes rasterise recoloured through their classes
- **desktop** — the Alt text field on image nodes
- **desktop** — D-31's image entry, the Fit well and the Crop grid
- **editor** — pasting svg source creates an svg node
- **desktop** — the image tool places a file or a pasted image
- **client** — resolve an svg node's fill and stroke classes
- **doc** — an svg node stores its markup verbatim
- **desktop** — asset bytes reach the canvas, decoded once
- **desktop** — the flatten carries image fills and flips
- **mcp** — upload_asset and place_image, one surface on both transports
- **editor** — flip horizontal and vertical in the position block
- **typeset** — list markers draw as real ink
- **canvas** — image fills as textured quads, and the flips
- **editor** — the shape tool draws rectangles, ellipses and lines
- **sync+desktop** — place now, cache locally, upload when the link allows
- **api** — upload and serve assets through R2, behind the extractor
- **client** — the image-fill and flip readers
- **doc** — object-scale-down and the v4 corner positions
- **store** — the asset table, insert-or-noop on the same bytes
- **doc** — one definition of a content-addressed asset name
- **doc** — the asset url and the list family enter the subset
- **editor** — the ink row carries the artboard's opacity and eye, dimmed
- **editor** — the D-18 Typography section in full
- **client** — leading, tracking and indent through the change seam
- **doc** — figure keywords replace within their axis; seed the scales
- **editor** — the glyph flatten draws the whole block
- **client** — the text run carries the full typography set
- **editor** — blur rows in Effects, the stroke style well picks dashes
- **typeset** — line layout: wrap, leading, tracking, align, rules, figures
- **canvas** — dashed and dotted borders, Chrome's measured pattern
- **editor** — text edits in place on the canvas (D-18)
- **client** — read border-dashed and border-dotted as a stroke style
- **canvas** — layer and backdrop blur, a separable gaussian offscreen
- **editor** — the gradient editor: kind, angle, stops
- **editor** — the paint scene proves gradients and shadows in the app
- **editor** — D-31's Effects rows and the gradient fill entry
- **client** — resolve blur-* and backdrop-blur-* through the theme
- **editor** — the flatten resolves gradients beside the fill
- **editor** — the fill row's minus, and removes take every mode
- **canvas** — linear, radial and conic gradients in oklab, with bg-blend
- **editor** — per-side stroke widths, designed then built
- **editor** — the flatten casts shadow-* and inset-shadow-*
- **editor** — the full picker, D-31's Custom tab
- **client** — the gradient and bg-blend readers
- **editor** — the stroke row grows D-31's width, style and position
- **client** — resolve shadow-* and inset-shadow-* through the theme
- **canvas** — drop and inner shadows in the paint rows and the shader
- **doc** — gradient angles, radial and conic kinds, stop positions
- **editor** — Selection colours, listed once and replaced everywhere
- **canvas** — the paint-words buffer, proven by per-side borders
- **editor** — a scene for the blend word and the bounds fields
- **editor** — the blend menu and z-* paint order
- **canvas** — blend modes drawn as pipeline runs in document order
- **client** — resolve the mix-blend family to the renderable modes
- **doc** — mix-blend accepts Tailwind's plus-lighter
- **editor** — the disabled X/Y pair says why on hover
- **editor** — scenes for the absolute, padding and corner states
- **editor** — the constraints pad re-anchors absolute nodes (D-29b)
- **editor** — Self, Order, per-corner radius and the baseline bar
- **editor** — the size menu, with min and max bounds (D-29b)
- **editor** — scrub any numeric field to change it
- **editor** — the rotation field in the Position block goes live
- **editor** — D-29's padding block, per side with a link toggle
- **editor** — D-29's direction segments and nine-dot anchor pad
- **editor** — rotate the selection by dragging outside a corner
- **canvas** — opacity-* multiplies down the subtree
- **editor** — dragging an absolute node writes its insets
- **canvas** — overflow-hidden clips a subtree
- **editor** — the selection chrome turns with the node
- **editor** — the position block writes absolute placement
- **editor** — hit test a rotated node where it is drawn
- **canvas** — cull a rotated node by the box its corners sweep
- **canvas** — per-corner radii, resolved from the rounded-* family
- **canvas** — rotate the quad about its centre in the vertex stage
- **editor** — resolve the rotate class family into an angle per node
- **editor** — opacity and radius are fields, not readouts
- **editor** — the focused field takes a typed number, and the math Figma hands expect
- **doc** — the layout model learns position, bounds and child overrides
- **editor** — comments land everywhere at once (D-49, D-50)
- **dashboard** — the rail and the grid take D-06's shape
- **editor** — the inspector grows D-37's Code tab, and D-36 sits right
- **editor** — context menus carry the D-57/D-58 inventories
- **editor** — toasts copied from the D-59 artboard
- **editor** — the export dialog copied from the D-56 artboard
- **editor** — the command palette and quick insert copied from D-54/D-55
- **editor** — the share modal copied from the D-51/D-52 artboards
- **collab** — public link settings — allow-copy and expiry (D-52)
- **api** — the share page gets its document (D-51's public half)
- **collab** — the share modal mints a real public link (D-51)
- **collab** — live cursors and follow mode in the desktop (D-47, D-48)
- **editor** — toasts (D-59)
- **editor** — right-click context menus, canvas and layer (D-57, D-58)
- **editor** — the export dialog (D-56)
- **editor** — quick insert (D-55)
- **editor** — the command palette (D-54)
- **editor** — the JSX panel shows the selection as source (D-37)
- **editor** — the state switcher previews interaction variants (D-36)
- **editor** — every frame is its own viewport — breakpoints resolve (D-35)
- **theme** — a token rename follows every usage
- **editor** — stroke on the canvas and in the inspector (D-31)
- **editor** — export a node to PNG (D-34), and the exact sRGB transform
- **editor** — variants as dropdowns, reset overrides, hide and lock
- **editor** — typography (D-30), and the merge split it stood on
- **editor** — search in file (D-28)
- **editor** — the Theme panel (D-27)
- **mcp** — create_component, place_instance, detach_node
- **editor** — the components library (D-26)
- **editor** — align and distribute actually align
- **editor** — pages are real (D-100)
- **editor** — the shortcuts sheet opens where the shortcuts are
- **editor** — a native menu bar, from the table the keyboard reads
- **editor** — rename a layer where its name is drawn
- **editor** — a resize snaps to the edges around it
- **mcp** — move_node reorders, not only reparents
- **editor** — drag to reorder, with a line that says where it lands
- **editor** — recent colours in the picker
- **editor** — a real colour picker, and set_token over MCP
- **editor** — the keyboard map, and a cheat sheet that cannot lie
- **editor** — group, ungroup, copy and paste
- **editor** — rename, delete and duplicate
- **editor** — move, marquee, multi-select, and a canvas that redraws
- **editor** — drag the handles to resize
- **goldens** — hold the text rasterizer, and give an agent create_text
- **editor** — text on the canvas, and the text tool back
- **canvas** — a glyph path through the existing pipeline
- **typeset** — a glyph atlas, packed and cached
- **typeset** — rasterize a glyph to coverage
- **typeset** — measure text, on every target the document runs on
- **editor** — the Fill row changes the fill, and nothing is silently dead
- **editor** — open from the grid, close the tab, fold layers and sections
- **editor** — wire the inspector, and give the canvas pan and zoom
- **canvas** — draw the eight selection handles
- **editor** — the floating toolbar, and tools that insert real nodes
- **editor** — click the canvas to select what is under the pointer
- **editor** — build the inspector from the D-16 artboard
- **editor** — build the rail from the D-16 artboard
- **editor** — build the editor's frame from the D-16 artboard

### Fixed

- **import** — harden Paper style, module, and theme splitting
- **client** — snapshot only removed nodes when undoing restructure
- **doc** — skip and roll back nested frames exceeding max drift
- **editor** — the image layer stays out of the solid fill row
- **editor** — a plain frame still offers clip content
- **goldens** — a dozen pixels of cross-rasteriser AA is not a break
- **editor** — the typography scene shows glyphs, not a mid-edit shell
- **goldens** — survive the container Chrome's small-window squash
- **goldens** — the blur cost sanity cap knows a software rasteriser
- **editor** — the gradient shape keyword stops posing as a solid fill
- **canvas** — eight y-samples in the shadow integral
- **editor** — the scene count follows the three new scene pairs
- **editor** — the gap field keeps its height beside the pad
- **xtask** — the walk skips .claude, where agent worktrees hold whole checkouts
- **editor** — the comment tool opens through open_comments, pins count by enumerate
- **editor** — the shortcuts sheet takes D-60's shape
- **editor** — follow pill, follow border and cursor tag match D-47/D-48
- **goldens** — the text golden gets a glyph tolerance of its own
- **collab** — presence repaints, survives idle, and resume survives a race
- **editor** — the rename field takes keystrokes again
- **editor** — put the keyboard in the search field, on both surfaces
- **editor** — an agent's edit appears when it lands, not on a keystroke
- **client** — reopening a document no longer overwrites its own nodes
- **editor** — a new frame is visible, fits the view, and text says it cannot
- **editor** — a new file can be built on
- **editor** — drop the doc comment whose table is gone
- **web** — follow the layer row's new shape, and use rfind

### Changed

- **client** — one flip reader resolves both serialisations
- split the seed tokens and the shadow pins at the 800-line cap
- **editor** — the inspector's field edits leave edit.rs at the cap
- **editor** — the field tests get their own file at the cap
- **editor** — the rail's enums live in rail.rs
- **desktop** — auth tests move out at the 800-line cap
- **editor** — split the paint panel at the 800-line cap
- **editor** — split the instance panel and tests at the 800-line cap
- split the editing actions and the canvas tests at the cap
- **canvas** — split the scene and hit test out of document.rs
- **editor** — split the live inspector out at the 800-line cap

### Reverted

- **dashboard** — the rail keeps its own order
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
