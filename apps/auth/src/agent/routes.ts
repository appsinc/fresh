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

/** The providers this server is configured for. A form is not a source of truth. */
const PROVIDERS = new Set(["github", "google"]);

/**
 * A request from this Worker to its own better-auth handler.
 *
 * **The `origin` header is not optional.** better-auth applies a CSRF check to
 * state-changing requests that carry a session, and a `Request` built in code
 * has no `Origin` — a browser adds one, nothing else does. Consent came back
 * `403 Missing or null Origin`, and the screen told the person their request
 * had expired, because every way the provider can decline to redirect arrives
 * at the same branch.
 *
 * It passed every test and every deploy. The suite drives the real Worker, so
 * it builds requests the same way and hits the same check — which better-auth
 * does not enforce against a localhost base URL. The only thing that could
 * have caught it is the thing that did: a browser, against production.
 */
function selfRequest(env: Env, path: string, body: unknown, cookie?: string): Request {
  const self = new URL(env.BETTER_AUTH_URL).origin;
  const headers: Record<string, string> = {
    "content-type": "application/json",
    // **`referer` is the one that works; `origin` is here for completeness.**
    // `Origin` is a forbidden request header and workerd enforces that — it is
    // stripped from a `Request` built in code, so setting it deployed green
    // and failed in exactly the same way. Under Node it is *not* stripped,
    // which is why a test asserting only `origin` passes and proves nothing.
    // better-auth accepts `origin || referer` (origin-check.mjs line 100).
    origin: self,
    referer: `${self}${path}`,
  };
  if (cookie) headers.cookie = cookie;
  return new Request(`${env.BETTER_AUTH_URL}${path}`, {
    method: "POST",
    headers,
    body: JSON.stringify(body),
  });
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

/**
 * Where a provider round trip comes back to, carrying the request with it.
 *
 * On the auth origin rather than the app's: it has to be somewhere that can
 * resume `authorize`, and the app is a different deployment that may not even
 * be installed on the machine the browser is running on (D-063).
 */
function resumeUrl(env: Env, oauthQuery: string): string {
  return `${env.BETTER_AUTH_URL}/agent/resume?oauth_query=${encodeURIComponent(oauthQuery)}`;
}

/**
 * Hand a sign-in off to GitHub or Google.
 *
 * **`oauth_query` is the whole trick, here as everywhere else.** The provider
 * plugin's before-hook sees it on any endpoint, stores the authorization
 * request, and for `sign-in/social` additionally threads it through the round
 * trip — so when the callback creates a session, its after-hook resumes
 * `authorize` rather than landing on `callbackURL`. That is why nothing here
 * constructs a return URL: constructing one would be guessing at state the
 * plugin already holds, and guessing wrong strands the agent.
 */
async function startSocial(auth: Auth, env: Env, provider: string, oauthQuery: string): Promise<Response> {
  const response = await auth.handler(
    selfRequest(env, "/api/auth/sign-in/social", {
      provider,
      // **The request rides on `callbackURL`, because nothing else survives.**
      //
      // The comment above describes how this was *meant* to work, and it
      // stopped: core's `/sign-in/social` validates its body against a schema
      // that does not know `oauth_query`, so the field is stripped before the
      // provider plugin's `before` hook can match on it. The hook never fires,
      // `addOAuthServerContext` is never called, and `generateState` embeds no
      // `serverContext` — measured by dumping `verification` after a redirect.
      //
      // Nothing errors. The 303 to github.com is perfectly correct, the person
      // signs in, and the callback lands them on `APP_URL` with a session while
      // the agent waits forever for a code. That is why two tests asserting the
      // *state record* caught it and a redirect assertion never could.
      //
      // `callbackURL` is a documented field that better-auth carries through
      // the round trip verbatim, so the signed query goes there and
      // `/agent/resume` picks it up. It is still signed, so a forged callback
      // cannot drive `authorize` with parameters of its own choosing.
      callbackURL: resumeUrl(env, oauthQuery),
      // Kept so that a future upstream fix resumes directly, which is strictly
      // better: the plugin holds the state and does not need a round trip
      // through a URL we constructed.
      oauth_query: oauthQuery,
    }),
  );

  const relayed = response.ok
    ? relay(response, await response.clone().json().catch(() => null))
    : null;
  return relayed ?? problem(
    "That sign-in method is unavailable",
    "Fresh could not reach the provider. Try email and password instead.",
    502,
  );
}

/** Mount `/agent/sign-in`, `/agent/sign-up`, `/agent/social` and `/agent/consent`. */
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
  // Both modes render the same screen, so they share one handler. The signed
  // query is carried on the link between them, which is why switching mode
  // does not restart the authorization request.
  for (const mode of ["sign-in", "sign-up"] as const) {
    app.get(`/agent/${mode}`, async (c) => {
      const query = await signedQuery(c, c.env.BETTER_AUTH_SECRET);
      if (!query) {
        return problem(
          "This sign-in link is not valid",
          "It was not produced by Fresh, or it has already expired.",
        );
      }
      // **A client that already knows which provider it wants says so, and we
      // do not ask again.** The desktop app offers GitHub, Google and a
      // password on its own first screen, so by the time a browser opens the
      // choice is usually already made; landing on a page that asks the same
      // question is the seam that makes two halves of one product feel like
      // two products.
      //
      // The hint rides in the authorize query, and `authorize` signs every
      // parameter it is given — `ba_param=fresh_provider` is in the signature
      // list, so `signedQuery` above has already established that Fresh issued
      // it. A forged link cannot put a provider here.
      const hint = query.get("fresh_provider");
      if (hint && PROVIDERS.has(hint)) {
        return startSocial(deps.auth(c.env), c.env, hint, query.toString());
      }

      const client = await clientName(deps.pool(c.env), query.get("client_id"));
      return c.html(signInPage({ oauthQuery: query.toString(), clientName: client?.name, mode }));
    });
  }

  /**
   * Back from GitHub or Google, with a session and the request still attached.
   *
   * The provider callback has already created the session and set its cookie;
   * all that is left is to re-enter `authorize`, which now finds a signed-in
   * person and goes on to consent. The query is **verified before it is
   * followed** — it is the same signature `/agent/sign-in` checks — so this is
   * not an open redirect dressed as a resume.
   */
  app.get("/agent/resume", async (c) => {
    const oauthQuery = c.req.query("oauth_query") ?? "";
    if (!(await verifyOAuthQueryParams(oauthQuery, c.env.BETTER_AUTH_SECRET))) {
      return problem(
        "This sign-in could not be completed",
        "The authorization request is missing or has expired.",
      );
    }
    return new Response(null, {
      status: 302,
      headers: { location: `${c.env.BETTER_AUTH_URL}/api/auth/oauth2/authorize?${oauthQuery}` },
    });
  });

  /** GitHub or Google, from the page's own button. */
  app.post("/agent/social", async (c) => {
    const form = await formBody(c.req.raw);
    const oauthQuery = form.oauth_query ?? "";
    if (!(await verifyOAuthQueryParams(oauthQuery, c.env.BETTER_AUTH_SECRET))) {
      return problem(
        "This sign-in could not be completed",
        "The authorization request is missing or has expired.",
      );
    }
    // Allow-listed, not relayed: `provider` arrives from a form, and better-auth
    // would otherwise be handed whatever string the page was edited to contain.
    if (!PROVIDERS.has(form.provider ?? "")) {
      return problem("Unknown sign-in method", "That provider is not one Fresh supports.");
    }
    return startSocial(deps.auth(c.env), c.env, form.provider ?? "", oauthQuery);
  });

  app.post("/agent/sign-up", async (c) => {
    const form = await formBody(c.req.raw);
    const oauthQuery = form.oauth_query ?? "";
    if (!(await verifyOAuthQueryParams(oauthQuery, c.env.BETTER_AUTH_SECRET))) {
      return problem(
        "This sign-up could not be completed",
        "The authorization request is missing or has expired.",
      );
    }

    const response = await deps.auth(c.env).handler(
      selfRequest(c.env, "/api/auth/sign-up/email", {
        name: form.name ?? "",
        email: form.email ?? "",
        password: form.password ?? "",
        oauth_query: oauthQuery,
      }),
    );

    if (!response.ok) {
      // Here the specific reason is safe to show — unlike sign-in, where it
      // would reveal whether an address has an account. On sign-up the person
      // has already supplied the address, and "that is taken" is the only
      // useful thing to say.
      const detail = (await response.clone().json().catch(() => null)) as { message?: string } | null;
      return new Response(
        signInPage({
          oauthQuery,
          mode: "sign-up",
          error: detail?.message ?? "That account could not be created.",
          email: form.email,
        }),
        { status: response.status, headers: HTML },
      );
    }

    const relayed = relay(response, await response.clone().json().catch(() => null));
    return relayed ?? problem(
      "Your account was created, but the request could not be resumed",
      "The authorization request expired while you were signing up.",
    );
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
      selfRequest(c.env, "/api/auth/sign-in/email", {
        email: form.email ?? "",
        password: form.password ?? "",
        oauth_query: oauthQuery,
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
    const sent = selfRequest(
      c.env,
      "/api/auth/oauth2/consent",
      { accept, oauth_query: oauthQuery },
      c.req.header("cookie") ?? "",
    );
    const response = await deps.auth(c.env).handler(sent);

    const body = await response.clone().json().catch(() => null);
    const relayed = relay(response, body);
    if (relayed) return relayed;

    // **Say what actually happened.** Below this line the screen tells the
    // person the request expired, which is a guess: every way the provider can
    // decline to produce a redirect arrives here looking identical. One of
    // those was mistaken for an expiry for an hour, so the status and shape go
    // to the log where the next person can read them. No `url` is logged —
    // that one carries the authorization code.
    console.error("consent produced no redirect", JSON.stringify({
      // Which of the two survived construction is the first thing to know:
      // one of them is dropped by the runtime and the other is not.
      sentOrigin: sent.headers.get("origin"),
      sentReferer: sent.headers.get("referer"),
      status: response.status,
      keys: body && typeof body === "object" ? Object.keys(body).sort() : typeof body,
      error: (body as { error?: string; message?: string } | null)?.error
        ?? (body as { message?: string } | null)?.message,
      accept,
    }));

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
