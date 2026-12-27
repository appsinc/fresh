/**
 * The auth Worker. better-auth on Hono, on Cloudflare Workers.
 * The only JavaScript in this repository (D-028).
 *
 * Owns identity, workspaces and billing: user, session, account, verification,
 * organization, member, invitation, the OAuth client and token tables, and the
 * subscription tables. It is also the OAuth 2.1 authorization server for
 * remote MCP.
 *
 * Issues tokens. Never verifies for anyone else — apps/api verifies its own,
 * locally, from claims carried in the token, so an MCP tool call costs no
 * round trip (D-045).
 *
 * Never writes a table apps/api owns. Two writers to one database collide the
 * first time nobody is watching.
 */

import { Hono } from "hono";
import { cors } from "hono/cors";
import { assertEnv, MissingEnvError, type Env } from "./env";
import { createAuth, stripeFor } from "./auth";
import { db } from "./db";
import { planFor } from "./billing/plan";
import { syncSeats } from "./billing/seats-sync";
import { countMembers, countSeats } from "./seats";
import { pendingFor } from "./invitations";
import { identityFor } from "./identity";
import { liveRevocations } from "./revocations";
import { normalizeRegistration } from "./registration";
import { agentRoutes } from "./agent/routes";

const app = new Hono<{ Bindings: Env }>();

/**
 * The editor on the apex calls `auth.` to exchange its session for an API token.
 *
 * That is a cross-origin request with credentials, so it needs CORS — and the
 * two rules that make CORS safe rather than theatre:
 *
 * **The origin is echoed from an allow-list, never `*`.** A wildcard is
 * incompatible with credentials by spec, and a handler that reflects whatever
 * `Origin` it was sent has no allow-list at all.
 *
 * **Only the apex is listed.** `view.` renders attacker-controlled artwork and
 * must never be able to ask for a token; that is the same boundary the
 * host-only session cookie draws, and it would be pointless to hold one and
 * not the other.
 */
app.use("/api/auth/*", async (c, next) => {
  const allowed = [c.env.APP_URL].filter(Boolean);
  return cors({
    origin: (origin) => (allowed.includes(origin) ? origin : null),
    allowMethods: ["GET", "POST", "OPTIONS"],
    allowHeaders: ["content-type", "authorization"],
    credentials: true,
    maxAge: 600,
  })(c, next);
});

/**
 * Liveness only, and deliberately so: it must answer before the environment is
 * complete, or a misconfigured deploy looks like a dead host instead of a
 * missing variable.
 */
app.get("/health", (c) => c.json({ ok: true }));

/**
 * Readiness: environment present, database reachable.
 *
 * Separate from `/health` because they answer different questions, and
 * conflating them is how a bad deploy passes its own check.
 */
app.get("/ready", async (c) => {
  try {
    assertEnv(c.env);
  } catch (err) {
    if (err instanceof MissingEnvError) {
      return c.json({ ok: false, missing: err.missing }, 503);
    }
    throw err;
  }
  try {
    await db(c.env).query("SELECT 1");
  } catch (err) {
    return c.json({ ok: false, database: (err as Error).message }, 503);
  }
  return c.json({ ok: true });
});

/**
 * Everything better-auth serves: sign-in, sign-up, OAuth, the organization
 * endpoints behind the workspace interface, Stripe checkout and the portal,
 * and the MCP authorization server.
 */
app.on(["GET", "POST"], "/api/auth/*", async (c) => {
  assertEnv(c.env);
  // A self-registering harness asks for a loopback redirect without declaring
  // itself native, and the OIDC default would make that invalid. See
  // `registration.ts` — this is the difference between a harness connecting
  // and a 400 it cannot do anything about.
  return createAuth(c.env).handler(await normalizeRegistration(c.req.raw));
});

/**
 * OAuth discovery, which lives at the **root** rather than under `/api/auth`.
 *
 * RFC 8414 and RFC 9728 fix these paths at the host root, and they are the
 * first request any agent harness makes — before it has a client id, before
 * there is a user. better-auth serves both, but only the `/api/auth/*`
 * catch-all below was mounted, so every one of them answered **404** and a
 * harness could not discover the server at all. Found by driving a harness
 * through the Worker rather than through better-auth's handler, which is the
 * difference between testing the deployment and testing the library.
 */
app.get("/.well-known/:document{oauth-authorization-server|oauth-protected-resource|openid-configuration}", async (c) => {
  assertEnv(c.env);
  return createAuth(c.env).handler(c.req.raw);
});

/**
 * Sign-in and consent for an agent's authorization request (D-063).
 *
 * Mounted before the better-auth catch-all only for reading order; the paths
 * do not overlap `/api/auth/*`.
 */
agentRoutes(app, {
  auth: (env) => createAuth(env),
  pool: (env) => db(env),
});

/**
 * What a workspace may currently do.
 *
 * `apps/api` reads this over a service binding (D-031) rather than deciding
 * for itself, so the read-only rule lives in exactly one place. Export is
 * absent from the response on purpose: it is never gated (D-050), so there is
 * no flag for a caller to get wrong.
 */
app.get("/internal/workspace/:id/plan", async (c) => {
  assertEnv(c.env);
  const pool = db(c.env);
  const id = c.req.param("id");
  const [plan, seats, members] = await Promise.all([
    planFor(pool, id),
    countSeats(pool, id),
    countMembers(pool, id),
  ]);
  return c.json({ ...plan, seats, members, monthlyUsd: members > 1 ? seats * 5 : 0 });
});

/**
 * Reconcile Stripe's quantity with the seat count.
 *
 * Called after a membership change. Idempotent, because the alternative is
 * caring about delivery exactly once for something that is a comparison.
 */
app.post("/internal/workspace/:id/seats/sync", async (c) => {
  assertEnv(c.env);
  const result = await syncSeats(db(c.env), stripeFor(c.env), c.req.param("id"));
  return c.json(result);
});

/**
 * The names behind a token's ids (D-086).
 *
 * `apps/api` reads this over the service binding to answer `/me`, because the
 * dashboard rail says *Puru's workspace* and a token carries only the id —
 * and because `user` and `organization` are this app's tables, which nothing
 * else may read directly (D-027, D-028).
 */
app.get("/internal/identity", async (c) => {
  assertEnv(c.env);
  const user = c.req.query("user");
  if (!user) return c.json({ error: "user is required" }, 400);
  return c.json(await identityFor(db(c.env), user, c.req.query("workspace")));
});

/**
 * Subjects whose tokens `apps/api` must refuse before they expire (D-045).
 *
 * Read over a service binding alongside the signing keys, not per request.
 * Bounded to the longest possible token life: anything older is dead weight,
 * because every token it could refuse has already expired on its own.
 */
app.get("/internal/revocations", async (c) => {
  assertEnv(c.env);
  return c.json({ revocations: await liveRevocations(db(c.env)) });
});

/**
 * Invitations waiting for an address.
 *
 * The app asks after sign-in so somebody invited before they had an account
 * is shown what is waiting rather than landing in an empty personal workspace
 * wondering where the team went (D-046). Accepting stays an act — being
 * placed inside somebody else's workspace by merely signing up would be a
 * surprise in the wrong direction.
 */
app.get("/internal/invitations", async (c) => {
  assertEnv(c.env);
  const email = c.req.query("email");
  if (!email) return c.json({ error: "email is required" }, 400);
  return c.json({ invitations: await pendingFor(db(c.env), email) });
});

/**
 * A missing variable should read as a missing variable.
 *
 * Without this it surfaces as a 500 with a stack trace, and the actual cause —
 * an unfilled `.dev.vars` — is three layers down.
 */
app.onError((err, c) => {
  if (err instanceof MissingEnvError) {
    console.error(err.message);
    return c.json({ error: "auth is not configured", missing: err.missing }, 503);
  }
  console.error(err);
  return c.json({ error: "internal error" }, 500);
});

export default app;
