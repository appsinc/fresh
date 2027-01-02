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

import { Hono, type Context } from "hono";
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
import { callerFor } from "./bearer";
import { ensureFirstPartyClient } from "./firstparty";
import {
  activateWorkspace,
  insertWorkspace,
  membersOf,
  membershipOf,
  membershipsFor,
} from "./workspace";
import { agentRoutes } from "./agent/routes";
import {
  cancelInvitation,
  invite,
  isRole,
  listInvitations,
  permissionFor,
  removeMember,
  setMemberRole,
} from "./team";
import { billingState, checkoutUrl, portalUrl } from "./billing/checkout";
import { resendSender } from "./email/send";
import { changed } from "./live";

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
function isLoopbackUrl(raw: string | undefined): boolean {
  if (!raw) return false;
  try {
    const host = new URL(raw).hostname;
    return host === "localhost" || host === "127.0.0.1";
  } catch {
    return false;
  }
}

/**
 * Origins allowed to make credentialed or bearer-authenticated browser calls to
 * `apps/auth`. Always includes `APP_URL`, plus local `:8800` web dev origins
 * only when running against a local stack. Never `*`, never `view.`.
 */
export function allowedCorsOrigins(env: Env): string[] {
  const origins = new Set<string>();
  if (env.APP_URL) {
    try {
      origins.add(new URL(env.APP_URL).origin);
    } catch {
      origins.add(env.APP_URL.replace(/\/+$/, ""));
    }
  }
  const localDev =
    isLoopbackUrl(env.BETTER_AUTH_URL) ||
    isLoopbackUrl(env.API_URL) ||
    isLoopbackUrl(env.APP_URL);
  if (localDev) {
    origins.add("http://127.0.0.1:8800");
    origins.add("http://localhost:8800");
  }
  return [...origins];
}

const CORS_PATHS = [
  "/api/auth/*",
  "/workspaces",
  "/workspaces/*",
  "/billing/*",
  "/invitations",
  "/invitations/*",
  "/agent/*",
] as const;

for (const path of CORS_PATHS) {
  app.use(path, async (c, next) => {
    const allowed = allowedCorsOrigins(c.env);
    return cors({
      origin: (origin) => (allowed.includes(origin) ? origin : null),
      allowMethods: ["GET", "POST", "PATCH", "PUT", "DELETE", "OPTIONS"],
      allowHeaders: ["content-type", "authorization"],
      credentials: true,
      maxAge: 600,
    })(c, next);
  });
}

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
  // The first-party desktop client, provisioned where the environment is in
  // hand (D-089). Only on `authorize`, which is the first step of every sign-in
  // and the one that fails with `invalid_target` when the client is not linked
  // to the API resource — so the cost is two idempotent statements per sign-in
  // rather than per request. See `firstparty.ts` for why this is not SQL in a
  // migration.
  if (new URL(c.req.url).pathname === "/api/auth/oauth2/authorize") {
    await ensureFirstPartyClient(db(c.env), c.env);
  }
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
 * The workspaces a person belongs to (D-089).
 *
 * Reached over public HTTPS with a bearer token, because the caller is the
 * **desktop app** — a client, like a browser. D-031 governs service-to-service
 * calls and says nothing about this.
 *
 * `apps/api` cannot answer it: `organization` and `member` are this app's
 * tables and nothing else reads them directly (D-027, D-028).
 */
app.get("/workspaces", async (c) => {
  assertEnv(c.env);
  const pool = db(c.env);
  const caller = await callerFor(pool, c.env, c.req.header("authorization"));
  if (!caller) return c.json({ error: "a valid access token is required" }, 401);
  return c.json({ workspaces: await membershipsFor(pool, caller.userId) });
});

/**
 * Create a workspace, with the caller as its owner.
 *
 * Here rather than in `apps/api` for the same reason the list is: one writer
 * per table. `insertWorkspace` carries the slug-collision retry D-075
 * measured, which is why creating the second workspace cannot be a second
 * implementation of creating the first.
 */
app.post("/workspaces", async (c) => {
  assertEnv(c.env);
  const pool = db(c.env);
  const caller = await callerFor(pool, c.env, c.req.header("authorization"));
  if (!caller) return c.json({ error: "a valid access token is required" }, 401);

  const body = await c.req.json<{ name?: unknown }>().catch(() => ({}) as { name?: unknown });
  const name = typeof body.name === "string" ? body.name.trim() : "";
  if (!name) return c.json({ error: "a name is required" }, 400);
  if (name.length > 120) return c.json({ error: "that name is too long" }, 400);

  // better-auth's own limit, applied here too: the plugin enforces it for a
  // session-driven create and this path does not go through the plugin.
  const existing = await membershipsFor(pool, caller.userId);
  if (existing.length >= 20) {
    return c.json({ error: "you are in as many workspaces as an account may hold" }, 409);
  }

  return c.json({ workspace: await insertWorkspace(pool, caller.userId, name) }, 201);
});

/**
 * Everyone in a workspace, for the dashboard's invite sheet.
 *
 * Membership is checked first: naming a workspace id is not the same as being
 * in it, and the answer carries colleagues' addresses.
 */
app.get("/workspaces/:id/members", async (c) => {
  assertEnv(c.env);
  const pool = db(c.env);
  const caller = await callerFor(pool, c.env, c.req.header("authorization"));
  if (!caller) return c.json({ error: "a valid access token is required" }, 401);

  const id = c.req.param("id");
  if (!(await membershipOf(pool, caller.userId, id))) {
    // The same answer as a workspace that does not exist.
    return c.json({ error: "not found" }, 404);
  }
  return c.json({ members: await membersOf(pool, id) });
});

/**
 * Switch the workspace the caller's next token is minted for (D-089).
 *
 * This writes `session."activeOrganizationId"`; the client then **refreshes
 * its token**, and the refresh grant re-runs `grant.ts` and picks the claim up.
 * Nothing here mints a JWT: the `org` claim still comes from the one function
 * that resolves it, and membership is re-checked there as well as here.
 *
 * **First party only, failing closed.** An agent's token was granted through a
 * consent screen that named one workspace. Letting it switch would make every
 * consent screen we have ever shown retroactively untrue — so a client that is
 * not one we shipped is refused here even though its *user* is a member of the
 * workspace it asked for. The marker is a `metadata` column only a migration
 * writes (`0003_first_party_client.sql`); nothing a registration body can
 * claim reaches it.
 */
app.post("/workspaces/:id/activate", async (c) => {
  assertEnv(c.env);
  const pool = db(c.env);
  const caller = await callerFor(pool, c.env, c.req.header("authorization"));
  if (!caller) return c.json({ error: "a valid access token is required" }, 401);
  if (!caller.firstParty) {
    return c.json(
      {
        error:
          "this token was granted for one workspace and cannot be moved to another. " +
          "Authorize again for the workspace you want.",
      },
      403,
    );
  }

  const workspace = await activateWorkspace(pool, caller.userId, c.req.param("id"));
  // Not a member: the same answer as a workspace that does not exist, because
  // telling the caller it exists is telling them something.
  if (!workspace) return c.json({ error: "not found" }, 404);
  return c.json({ workspace });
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

// ---- the team, for a caller holding an access token (D-096) ----------------
//
// `team.ts` says why these are not better-auth's own organization routes:
// those resolve a session cookie and the desktop has an OAuth JWT. Every one
// of these resolves the caller the same way `/workspaces` already does, and
// checks membership before it answers — naming a workspace id is not the
// same as being in it.

/** The caller, their membership, and the pool — or the response that refuses. */
async function inWorkspace(c: Context<{ Bindings: Env }>) {
  assertEnv(c.env);
  const pool = db(c.env);
  const caller = await callerFor(pool, c.env, c.req.header("authorization"));
  if (!caller) {
    return { refused: c.json({ error: "a valid access token is required" }, 401) } as const;
  }
  // A generic `Context` types every parameter as possibly absent; these
  // routes all declare `:id`, so an absent one is a routing bug and the same
  // 404 is the honest answer either way.
  const id = c.req.param("id");
  const membership = id ? await membershipOf(pool, caller.userId, id) : null;
  if (!id || !membership) {
    // The same answer as a workspace that does not exist.
    return { refused: c.json({ error: "not found" }, 404) } as const;
  }
  return { pool, caller, membership, workspaceId: id } as const;
}

app.get("/workspaces/:id/invitations", async (c) => {
  const ctx = await inWorkspace(c);
  if ("refused" in ctx) return ctx.refused;
  return c.json({
    invitations: await listInvitations(ctx.pool, ctx.workspaceId),
    permission: permissionFor(ctx.membership.role),
  });
});

app.post("/workspaces/:id/invitations", async (c) => {
  const ctx = await inWorkspace(c);
  if ("refused" in ctx) return ctx.refused;

  const body = await c.req
    .json<{ email?: unknown; role?: unknown }>()
    .catch(() => ({}) as { email?: unknown; role?: unknown });
  const email = typeof body.email === "string" ? body.email : "";
  const role = isRole(body.role) ? body.role : "member";

  const me = await identityFor(ctx.pool, ctx.caller.userId, ctx.workspaceId);
  const sender = resendSender(c.env.RESEND_API_KEY, c.env.EMAIL_FROM, c.env.EMAIL_REPLY_TO);
  const outcome = await invite(ctx.pool, sender, c.env.APP_URL, {
    organizationId: ctx.workspaceId,
    workspaceName: ctx.membership.name,
    inviterId: ctx.caller.userId,
    inviterName: me.user?.name || me.user?.email || "A teammate",
    callerRole: ctx.membership.role,
    email,
    role,
    // The plugin's own expiry, so an invitation from here and one from the
    // web live exactly as long as each other.
    expiresInSeconds: 60 * 60 * 24 * 7,
  });
  if (!outcome.ok) return c.json({ error: outcome.error }, outcome.status);
  await changed(c.env, ctx.workspaceId, "team");
  // `emailed` travels with the invitation: the row exists either way, and
  // the person who invited somebody is the only one who can tell them by
  // another route if the mail did not go.
  return c.json({ invitation: outcome.invitation, emailed: outcome.emailed }, 201);
});

app.delete("/workspaces/:id/invitations/:invitationId", async (c) => {
  const ctx = await inWorkspace(c);
  if ("refused" in ctx) return ctx.refused;
  if (!permissionFor(ctx.membership.role).manage) {
    return c.json({ error: "only an owner or an admin can withdraw an invitation" }, 403);
  }
  const removed = await cancelInvitation(ctx.pool, ctx.workspaceId, c.req.param("invitationId") ?? "");
  if (!removed) return c.json({ error: "not found" }, 404);
  await changed(c.env, ctx.workspaceId, "team");
  return c.json({ ok: true });
});

app.patch("/workspaces/:id/members/:userId", async (c) => {
  const ctx = await inWorkspace(c);
  if ("refused" in ctx) return ctx.refused;
  const body = await c.req.json<{ role?: unknown }>().catch(() => ({}) as { role?: unknown });
  if (!isRole(body.role)) return c.json({ error: "a role is required" }, 400);

  const outcome = await setMemberRole(ctx.pool, {
    organizationId: ctx.workspaceId,
    userId: c.req.param("userId") ?? "",
    role: body.role,
    callerRole: ctx.membership.role,
  });
  if (!outcome.ok) return c.json({ error: outcome.error }, outcome.status);
  await changed(c.env, ctx.workspaceId, "team");
  return c.json({ ok: true });
});

app.delete("/workspaces/:id/members/:userId", async (c) => {
  const ctx = await inWorkspace(c);
  if ("refused" in ctx) return ctx.refused;

  const outcome = await removeMember(ctx.pool, {
    organizationId: ctx.workspaceId,
    userId: c.req.param("userId") ?? "",
    callerRole: ctx.membership.role,
    callerUserId: ctx.caller.userId,
  });
  if (!outcome.ok) return c.json({ error: outcome.error }, outcome.status);

  // A seat freed is a seat Stripe should stop charging for, now rather than
  // at the next webhook (D-049).
  await syncSeats(ctx.pool, stripeFor(c.env), ctx.workspaceId).catch((error: unknown) => {
    console.error(`seat sync after removal failed: ${String(error)}`);
  });
  // Two slices: one fewer person, and one fewer seat on the invoice.
  await changed(c.env, ctx.workspaceId, "team");
  await changed(c.env, ctx.workspaceId, "billing");
  return c.json({ ok: true });
});

// ---- paying ----------------------------------------------------------------

app.get("/workspaces/:id/billing", async (c) => {
  const ctx = await inWorkspace(c);
  if ("refused" in ctx) return ctx.refused;
  return c.json(
    await billingState(ctx.pool, stripeFor(c.env), {
      organizationId: ctx.workspaceId,
      callerRole: ctx.membership.role,
      priceId: c.env.STRIPE_SEAT_PRICE_ID,
    }),
  );
});

/**
 * Start paying. Returns a Stripe-hosted URL for the app to open in a browser.
 *
 * The card never reaches us and never reaches the app — see `checkout.ts`.
 */
app.post("/workspaces/:id/billing/checkout", async (c) => {
  const ctx = await inWorkspace(c);
  if ("refused" in ctx) return ctx.refused;
  const me = await identityFor(ctx.pool, ctx.caller.userId, ctx.workspaceId);
  const link = await checkoutUrl(ctx.pool, stripeFor(c.env), {
    organizationId: ctx.workspaceId,
    workspaceName: ctx.membership.name,
    callerRole: ctx.membership.role,
    callerEmail: me.user?.email ?? "",
    priceId: c.env.STRIPE_SEAT_PRICE_ID,
    appUrl: c.env.APP_URL,
  });
  return link.ok ? c.json({ url: link.url }) : c.json({ error: link.error }, link.status);
});

app.post("/workspaces/:id/billing/portal", async (c) => {
  const ctx = await inWorkspace(c);
  if ("refused" in ctx) return ctx.refused;
  const link = await portalUrl(ctx.pool, stripeFor(c.env), {
    organizationId: ctx.workspaceId,
    callerRole: ctx.membership.role,
    appUrl: c.env.APP_URL,
  });
  return link.ok ? c.json({ url: link.url }) : c.json({ error: link.error }, link.status);
});
