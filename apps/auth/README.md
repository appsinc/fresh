# apps/auth

better-auth on Hono, on Cloudflare Workers. **The only JavaScript in this repository.**

Not Node — a Worker. Same `wrangler deploy`, same edge, same Hyperdrive binding as
everything else. The only genuinely new thing is a second language.

Specs: [`0028-auth-and-identity`](../../docs/specs/0028-auth-and-identity.md) and
[`0032-billing`](../../docs/specs/0032-billing.md).

## Why this is not Rust

The thing we wanted does not exist in Rust. The top of the language's authentication
category is entirely primitives — `jsonwebtoken`, `password-hash`, `argon2`, `oauth2`. Four
Rust ports of better-auth were evaluated: all target axum/tokio servers rather than
Workers, all are pre-1.0, and the newest has neither organizations nor API keys — the two
things D-14, D-51 and D-62 need.

**The argument that forced Rust on `apps/api` is silent here.** Auth touches no document
code: no parser, no CRDT, no tool surface. There is nothing to duplicate (D-028).

## Owns

Identity, workspaces and billing: `user`, `session`, `account`, `verification`,
`organization`, `member`, `invitation`, `jwks`, the OAuth client and token tables, and
`subscription`. Plus two of our own: `revocation` and `stripe_event`.

**Never writes a table `apps/api` owns.** Two writers to one database collide the first
time nobody is watching.

## Vocabulary

The schema and the plugin say `organization`. The product says **workspace** (D-048), and
that word belongs in every string a person can read — labels, emails, errors, routes.
`roleLabel()` maps the four stored roles to what a person actually reads.

| Stored | Product | Seat |
|---|---|---|
| `owner` | Owner | **paid** |
| `admin` | Can edit | **paid** |
| `member` | Can comment | free |
| `viewer` | Can view | free |

## Running it

```sh
just db-up                      # Postgres on 5433, not 5432
cp apps/auth/.dev.vars.example apps/auth/.dev.vars
cp apps/auth/.env.example apps/auth/.env
cd apps/auth && bun install && bun run migrate
just auth                       # wrangler dev
```

Port 5433 is deliberate: a developer machine very often already runs Postgres, and a
collision on 5432 does not fail — it connects you to the wrong database, which answers.

## Schema

**Generated, not hand-written.** `just auth-schema` regenerates
`migrations/0001_better_auth.sql` from `src/auth.ts` through better-auth's CLI. The plugins
own those table shapes; hand-writing them was tried first and got the column casing and
half the table names wrong, which fails at the first insert rather than at migration time.

`migrations/0002_canvas.sql` is ours and is hand-written, because those two tables are ours.

## Tests

`just auth-check`, or `bun run test`. Against **real Postgres**, one schema per test file.
Nothing that decides access is mocked (`AGENTS.md`, **Testing**).

The billing suite talks to Stripe's real test-mode API when `STRIPE_SECRET_KEY` and
`STRIPE_SEAT_PRICE_ID` are set, and announces loudly when it skips — a suite that silently
skips its only real integration reads as a passing one.

Five properties are asserted rather than reviewed, because each is something a framework
default or a careless config change can silently undo:

- the session cookie is **host-only** — `view.` renders attacker-controlled artwork, so a
  domain cookie would turn a renderer bug into session theft
- **export works in every plan state and for every role**, including cancelled and free
  (D-050, D-040)
- adding a second member **moves nothing** — same workspace id, same slug, so no file
  moves and no share link breaks (D-046)
- an out-of-order, duplicated webhook storm reaches the same state as a clean delivery
  (D-052)
- a sign-up still succeeds when the mail provider is down (D-051)

## Secrets

`.dev.vars` for the Worker, `.env` for the test runner and scripts. Both gitignored; both
have a committed `.example` with every key and **empty values**. The Worker validates its
environment at startup and names everything missing at once — filling in twelve variables
should not take twelve restarts.

## Email

Eighteen templates (`0032-billing.md`), built with **React Email + Tailwind** and sent
through Resend. `bun run email` starts the preview server.

**Tailwind, not inline styles.** Every template renders inside React Email's `<Tailwind>`,
which compiles the classes and inlines the result — what ships is `style` attributes, not a
stylesheet a client can strip. Three constraints the shell does not break, because email is
not a browser:

- **No `flex`, `grid`, `gap` or `space-*`.** Outlook renders through Word and ignores all of
  them. Columns come from `<Row>`/`<Column>`, which are real tables.
- **`pixelBasedPreset` is required.** Without it Tailwind emits `rem` and a client with no
  root font size renders the email at a size nobody chose.
- **No SVG.** Gmail, Outlook and Yahoo strip it, so the logo is a PNG.

Tests in `tests/email.test.tsx` assert all three, so a regression fails the build rather
than arriving in somebody's inbox.

### The logo has to be hosted

`assets/email/canvas-logo.png` and `canvas-logo-reversed.png` are the source files, exported
from the design file at 2× and converted to sRGB — a mail client that ignores colour
profiles would otherwise render the brand red as `#EA3E32` instead of `#FF2121`.

They are served from the **`canvas-cdn` R2 bucket** under `emails/`, which is the base URL
in `src/email/templates/layout.tsx`. Re-upload after changing either file:

```sh
export CLOUDFLARE_ACCOUNT_ID=42f6743a8ea4dc218759e4a0d8e57871
wrangler r2 object put canvas-cdn/emails/canvas-logo.png \
  --file assets/email/canvas-logo.png --ct image/png \
  --cc "public,max-age=31536000,immutable" --remote
```

They are published **immutable for a year**, so a changed logo wants a new filename rather
than an overwrite — otherwise already-delivered mail keeps showing the old one for as long
as the recipient's client caches it.

> **The current base is an `r2.dev` development URL.** Cloudflare rate-limits those and does
> not intend them for production traffic, so the bucket needs a custom domain before launch.
> Email is the worst place to meet a rate limit: the image fails for the recipient, silently,
> long after we sent it and with no way for us to notice.

A deployment serving assets from elsewhere calls `setAssetBase()` once at startup.
