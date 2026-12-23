/**
 * The auth Worker. better-auth on Hono, on Cloudflare Workers.
 * The only JavaScript in this repository (D-028).
 *
 * Owns identity and organizations: user, session, account, verification,
 * organization, member, invitation, and the OAuth client and token tables.
 * It is also the OAuth 2.1 authorization server for remote MCP, through
 * @better-auth/mcp.
 *
 * Issues tokens. Never verifies for anyone else — apps/api verifies its own,
 * locally, from claims carried in the token, so an MCP tool call costs no
 * round trip.
 *
 * Never writes a table apps/api owns. Two writers to one database collide the
 * first time nobody is watching.
 *
 * Unblocked by docs/todos/02-up-next/0028-better-auth-hyperdrive-spike.md —
 * clear better-auth#2274 (Hyperdrive connection string timeout) before building
 * on this.
 */

import { Hono } from "hono";

type Env = {
  DB: Hyperdrive;
};

const app = new Hono<{ Bindings: Env }>();

app.get("/health", (c) => c.json({ ok: true }));

// better-auth mounts here once the spike clears.
// app.on(["GET", "POST"], "/api/auth/*", (c) => auth(c.env).handler(c.req.raw));

export default app;
