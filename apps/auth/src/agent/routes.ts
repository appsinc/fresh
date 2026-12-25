/**
 * Sign-in and consent for an agent's authorization request.
 *
 * These are the pages `loginPage` and `consentPage` point at. They are plain
 * form posts that re-enter better-auth's own endpoints — this module renders
 * and relays, it never decides. The authorization decision stays inside the
 * provider, which is the only thing holding the signed query's secret and the
 * authorization code.
 *
 * **The signed query is the whole state of the flow.** `authorize` hands it to
 * us on the URL (`?...&sig=...`), and every step forward carries it back in a
 * hidden field. Nothing is stored between requests, which is why this works on
 * a Worker with no session affinity.
 */

import type { Context } from "hono";
import { verifyOAuthQueryParams } from "@better-auth/oauth-provider";
import type { Pool } from "pg";
import type { Env } from "../env";
import { grantFor } from "../grant";
import { consentPage, problemPage, signInPage } from "./page";

type Auth = { handler: (request: Request) => Promise<Response> };

const HTML = { "content-type": "text/html; charset=utf-8" } as const;

/** 400 with a page rather than JSON: a person is reading this, not a program. */
function problem(summary: string, detail: string, status = 400): Response {
  return new Response(problemPage(summary, detail), { status, headers: HTML });
}

/**
 * The signed query, verified.
 *
 * **Verifying on GET matters even though every POST re-verifies.** Without it
 * these pages would render whatever a crafted link told them to — an attacker
 * could put any client name and any workspace on a genuine Fresh page and send
 * it to somebody. The signature is what makes the screen's claims the
 * authorization server's rather than the link author's.
 */
async function signedQuery(c: Context<{ Bindings: Env }>, secret: string): Promise<URLSearchParams | null> {
  const query = new URL(c.req.url).search.slice(1);
  if (!query) return null;
  return (await verifyOAuthQueryParams(query, secret)) ? new URLSearchParams(query) : null;
}

/** The registered client's display name, for the screen that names it. */
async function clientName(pool: Pool, clientId: string | null): Promise<{ name: string; uri: string | null } | null> {
  if (!clientId) return null;
  const { rows } = await pool.query<{ name: string | null; uri: string | null }>(
    `SELECT name, uri FROM "oauthClient" WHERE "clientId" = $1`,
    [clientId],
  );
  const row = rows[0];
  if (!row) return null;
  // A client registered without a name still has to be called something, and
  // "an application" is more honest than its random client id.
  return { name: row.name?.trim() || "An application", uri: row.uri };
}

/**
 * Relay better-auth's `{ redirect, url }` answer as a real redirect.
 *
 * Its endpoints answer a form post with JSON because they are designed to be
 * called by a script. We are a form, so the browser needs a 303 — and any
 * cookies it set (a new session, after sign-in) have to come with it, or the
 * next request arrives signed out.
 */
function relay(response: Response, body: unknown): Response | null {
  const url = (body as { url?: string; redirectURI?: string } | null)?.url
    ?? (body as { redirectURI?: string } | null)?.redirectURI;
  if (!url) return null;

  const headers = new Headers({ location: url });
  for (const cookie of response.headers.getSetCookie?.() ?? []) {
    headers.append("set-cookie", cookie);
  }
  // 303: the browser must GET the redirect target, not repeat the POST.
  return new Response(null, { status: 303, headers });
}

/** Parse a form post, tolerating either encoding a browser might send. */
async function formBody(request: Request): Promise<Record<string, string>> {
  const form = await request.formData();
  const out: Record<string, string> = {};
  form.forEach((value, key) => {
    if (typeof value === "string") out[key] = value;
  });
  return out;
}

/** Mount `/agent/sign-in` and `/agent/consent`. */
export function agentRoutes(
  app: {
    get: (path: string, handler: (c: Context<{ Bindings: Env }>) => Promise<Response>) => unknown;
    post: (path: string, handler: (c: Context<{ Bindings: Env }>) => Promise<Response>) => unknown;
  },
  deps: {
    auth: (env: Env) => Auth;
    pool: (env: Env) => Pool;
  },
): void {
  app.get("/agent/sign-in", async (c) => {
    const query = await signedQuery(c, c.env.BETTER_AUTH_SECRET);
    if (!query) {
      return problem(
        "This sign-in link is not valid",
        "It was not produced by Fresh, or it has already expired.",
      );
    }
    const client = await clientName(deps.pool(c.env), query.get("client_id"));
    return c.html(signInPage({ oauthQuery: query.toString(), clientName: client?.name }));
  });

  app.post("/agent/sign-in", async (c) => {
    const form = await formBody(c.req.raw);
    const oauthQuery = form.oauth_query ?? "";
    if (!(await verifyOAuthQueryParams(oauthQuery, c.env.BETTER_AUTH_SECRET))) {
      return problem(
        "This sign-in could not be completed",
        "The authorization request is missing or has expired.",
      );
    }

    // `oauth_query` is what resumes the flow: the provider matches on its
    // presence and, once the session exists, redirects on to consent.
    const response = await deps.auth(c.env).handler(
      new Request(`${c.env.BETTER_AUTH_URL}/api/auth/sign-in/email`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          email: form.email ?? "",
          password: form.password ?? "",
          oauth_query: oauthQuery,
        }),
      }),
    );

    if (!response.ok) {
      // Deliberately one message for every failure. Distinguishing "no such
      // account" from "wrong password" would turn this form into a way to ask
      // whether somebody has a Fresh account.
      return new Response(
        signInPage({
          oauthQuery,
          error: "That email and password did not match an account.",
          email: form.email,
        }),
        { status: 401, headers: HTML },
      );
    }

    const relayed = relay(response, await response.clone().json().catch(() => null));
    return relayed ?? problem(
      "Signed in, but the agent's request could not be resumed",
      "The authorization request expired while you were signing in.",
    );
  });

  app.get("/agent/consent", async (c) => {
    const query = await signedQuery(c, c.env.BETTER_AUTH_SECRET);
    if (!query) {
      return problem(
        "This authorization link is not valid",
        "It was not produced by Fresh, or it has already expired.",
      );
    }

    const pool = deps.pool(c.env);
    const session = await sessionFor(deps.auth(c.env), c.env, c.req.header("cookie") ?? "");
    if (!session) {
      // Arriving here signed out is ordinary: a cookie can expire between
      // `authorize` and this page. Sending them to sign in with the same
      // signed query resumes the flow rather than ending it.
      return new Response(null, {
        status: 303,
        headers: { location: `/agent/sign-in?${query.toString()}` },
      });
    }

    const grant = await grantFor(pool, session.userId, session.sessionId);
    if (!grant) {
      return problem(
        "This account has no workspace yet",
        "An agent can only be given access to a workspace. Open Fresh once to finish setting up your account, then connect the agent again.",
      );
    }

    const client = await clientName(pool, query.get("client_id"));
    return c.html(
      consentPage({
        clientName: client?.name ?? "An application",
        clientUri: client?.uri,
        grant,
        scopes: (query.get("scope") ?? "").split(" ").filter(Boolean),
        userEmail: session.email,
        oauthQuery: query.toString(),
      }),
    );
  });

  app.post("/agent/consent", async (c) => {
    const form = await formBody(c.req.raw);
    const oauthQuery = form.oauth_query ?? "";
    if (!(await verifyOAuthQueryParams(oauthQuery, c.env.BETTER_AUTH_SECRET))) {
      return problem(
        "This authorization could not be completed",
        "The request is missing or has expired.",
      );
    }

    const accept = form.decision === "allow";
    const response = await deps.auth(c.env).handler(
      new Request(`${c.env.BETTER_AUTH_URL}/api/auth/oauth2/consent`, {
        method: "POST",
        headers: {
          "content-type": "application/json",
          cookie: c.req.header("cookie") ?? "",
        },
        body: JSON.stringify({ accept, oauth_query: oauthQuery }),
      }),
    );

    const body = await response.clone().json().catch(() => null);
    const relayed = relay(response, body);
    if (relayed) return relayed;

    // A denial the provider could not turn into a redirect still has to read
    // as a finished decision rather than a failure — the person did choose.
    if (!accept) {
      return problem(
        "Access denied",
        "The agent was not given access to your workspace. You can close this window.",
        200,
      );
    }
    return problem(
      "This authorization could not be completed",
      "The request expired before it was answered.",
    );
  });
}

/** The signed-in user, read through better-auth rather than from the cookie. */
async function sessionFor(
  auth: Auth,
  env: Env,
  cookie: string,
): Promise<{ userId: string; sessionId: string; email: string } | null> {
  if (!cookie) return null;
  const response = await auth.handler(
    new Request(`${env.BETTER_AUTH_URL}/api/auth/get-session`, { headers: { cookie } }),
  );
  if (!response.ok) return null;
  const body = (await response.json().catch(() => null)) as
    | { session?: { id?: string; userId?: string }; user?: { id?: string; email?: string } }
    | null;
  const userId = body?.user?.id ?? body?.session?.userId;
  const sessionId = body?.session?.id;
  if (!userId || !sessionId) return null;
  return { userId, sessionId, email: body?.user?.email ?? "" };
}
