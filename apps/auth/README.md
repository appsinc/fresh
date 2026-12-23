# apps/auth

better-auth on Hono, on Cloudflare Workers. **The only JavaScript in this repository.**

Not Node — a Worker. Same `wrangler deploy`, same edge, same Hyperdrive binding as
everything else. The only genuinely new thing is a second language.

## Why this is not Rust

The thing we wanted does not exist in Rust. The top of the language's authentication
category is entirely primitives — `jsonwebtoken`, `password-hash`, `argon2`, `oauth2`. The
closest thing to a framework does 219k downloads a month. Four Rust ports of better-auth
were evaluated: all target axum/tokio servers rather than Workers, all are pre-1.0, one was
archived mid-November with *"should not protect production data yet"*, and the newest has
neither organizations nor API keys — the two things D-14, D-51 and D-62 need.

**The argument that forced Rust on `apps/api` is silent here.** Auth touches no document
code: no parser, no CRDT, no tool surface. There is nothing to duplicate (D-028).

## Owns

Identity and organizations: `user`, `session`, `account`, `verification`, `organization`,
`member`, `invitation`, and the OAuth client and token tables. Its own migrations.

It is also the **OAuth 2.1 authorization server** for remote MCP, through
`@better-auth/mcp`, which implements the MCP `2026-07-28` authorization profile.

## Rules

- **Issues tokens. Never verifies for anyone else** — `apps/api` verifies its own.
- Never writes a table `apps/api` owns. Two writers to one database collide the first time
  nobody is watching.
- Reachable from other Workers **only over a service binding**. Public HTTPS is limited to
  the routes a browser must reach, which keeps the attack surface to the OAuth endpoints
  (D-031).
- **Do not build a JS monorepo for one package.** Own `package.json`, own lockfile, own
  wrangler config. No workspaces, no turbo, no shared tsconfig. A second JS package is a
  decision, not a convenience.
