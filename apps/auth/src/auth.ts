/**
 * The better-auth instance: identity, workspaces, MCP authorization, billing.
 *
 * A factory rather than a module-level constant, because a Worker gets its
 * configuration from the request's `env` rather than from `process`.
 *
 * Vocabulary note that matters throughout this file: the plugin and the schema
 * say "organization". The product says **workspace** (D-048), and that word
 * belongs in every string a person can read.
 */

import { betterAuth } from "better-auth";
import { jwt, organization } from "better-auth/plugins";
import { ac, roles } from "./roles";
import { mcp } from "@better-auth/mcp";
import { stripe as stripePlugin } from "@better-auth/stripe";
import Stripe from "stripe";
import type { Pool } from "pg";
import type { Env } from "./env";
import { db } from "./db";
import { countSeats, roleLabel } from "./seats";
import { syncSeats } from "./billing/seats-sync";
import { handleStripeEvent } from "./billing/webhook";
import { revoke, unrevoke } from "./revocations";
import {
  paymentFailedEmail,
  resetPasswordEmail,
  verifyAddressEmail,
  workspaceInvitationEmail,
  sendQuietly,
} from "./email/mail";
import { resendSender, type Sender } from "./email/send";
import { personalWorkspaceName, slugFor } from "./workspace";
import { grantFor } from "./grant";

export type AuthDeps = {
  pool?: Pool;
  sender?: Sender;
  stripeClient?: Stripe;
};

export function stripeFor(env: Env): Stripe {
  return new Stripe(env.STRIPE_SECRET_KEY, {
    // Workers have fetch, not Node's http. Without this the SDK reaches for
    // `node:http` and fails at the first call rather than at construction.
    httpClient: Stripe.createFetchHttpClient(),
  });
}

export function createAuth(env: Env, deps: AuthDeps = {}) {
  const pool = deps.pool ?? db(env);
  const send = deps.sender ?? resendSender(env.RESEND_API_KEY, env.EMAIL_FROM, env.EMAIL_REPLY_TO);
  const stripeClient = deps.stripeClient ?? stripeFor(env);

  return betterAuth({
    database: pool,
    secret: env.BETTER_AUTH_SECRET,
    baseURL: env.BETTER_AUTH_URL,
    trustedOrigins: [env.APP_URL],

    emailAndPassword: {
      enabled: true,
      // Password, not magic link (D-041): the desktop app has to work for
      // somebody on a plane with no reachable mail client.
      requireEmailVerification: false,
      sendResetPassword: async ({ user, url }) => {
        await sendQuietly(send, await resetPasswordEmail(user.email, { url }), "reset-password");
      },
    },

    emailVerification: {
      sendOnSignUp: true,
      autoSignInAfterVerification: true,
      sendVerificationEmail: async ({ user, url }) => {
        await sendQuietly(send, await verifyAddressEmail(user.email, { url, name: user.name }), "verify-address");
      },
    },

    socialProviders: {
      // GitHub first, as the designs show (D-02). We are git-native and most
      // of our users already have one.
      github: {
        clientId: env.GITHUB_CLIENT_ID,
        clientSecret: env.GITHUB_CLIENT_SECRET,
      },
      google: {
        clientId: env.GOOGLE_CLIENT_ID,
        clientSecret: env.GOOGLE_CLIENT_SECRET,
      },
    },

    account: {
      accountLinking: {
        // The same verified email through a second provider is the same user,
        // not a duplicate. Both providers below verify addresses themselves.
        enabled: true,
        trustedProviders: ["github", "google"],
      },
    },

    session: {
      cookieCache: { enabled: true, maxAge: 60 },
    },

    advanced: {
      // **Host-only, never a domain cookie.** `view.` renders
      // attacker-controlled artwork; a `.fresh.new` cookie would turn any
      // renderer bug into session theft (0014-system-design.md). This is the
      // single most dangerous default in the whole config, which is why
      // tests/cookie-scope.test.ts asserts it rather than trusting review.
      crossSubDomainCookies: { enabled: false },
      useSecureCookies: true,
      defaultCookieAttributes: { sameSite: "lax", httpOnly: true },
    },

    databaseHooks: {
      user: {
        create: {
          after: async (user) => {
            // A user without a workspace is a broken state, not a transient
            // one (D-046). Creating it here means every path that can make a
            // user — email, GitHub, Google, an accepted invitation — gets one.
            await ensurePersonalWorkspace(pool, user.id, user.name, user.email);
          },
        },
      },
    },

    plugins: [
      organization({
        // Four fixed roles (D-043), as a capability matrix in `roles.ts`.
        // `viewer` is ours; the rest are the plugin's names. `roleLabel` maps
        // all four to what a person actually reads (D-048).
        ac,
        roles,
        allowUserToCreateOrganization: true,

        // Stripe's quantity follows the seat count on every membership
        // change, including the ones that *lower* it. Hanging this off hooks
        // rather than off each endpoint means a path added later cannot
        // forget to bill, or forget to stop billing.
        organizationHooks: {
          afterAddMember: async ({ member }) => {
            await syncSeatsQuietly(pool, stripeClient, member.organizationId);
          },
          afterRemoveMember: async ({ member, user }) => {
            // The one case local verification cannot wait out: a removed
            // person holds a valid token for up to fifteen more minutes
            // (D-045). Written before the seat sync, because losing access is
            // the part that matters and billing can be reconciled later.
            await revoke(pool, "user", user.id, "removed from workspace");
            await syncSeatsQuietly(pool, stripeClient, member.organizationId);
          },
          afterUpdateMemberRole: async ({ member }) => {
            await syncSeatsQuietly(pool, stripeClient, member.organizationId);
          },
          afterAcceptInvitation: async ({ invitation, member }) => {
            // Re-invited after being removed. Clearing the revocation here
            // means they work immediately rather than waiting out a lockout
            // nobody could explain to them.
            await unrevoke(pool, "user", member.userId);
            await syncSeatsQuietly(pool, stripeClient, invitation.organizationId);
          },
        },
        organizationLimit: 20,
        invitationExpiresIn: 60 * 60 * 24 * 7,
        sendInvitationEmail: async (data) => {
          const url = `${env.APP_URL}/invite/${data.id}`;
          await sendQuietly(
            send,
            await workspaceInvitationEmail(data.email, {
              url,
              workspaceName: data.organization.name,
              inviterName: data.inviter.user.name || data.inviter.user.email,
              roleLabel: roleLabel(String(data.role ?? "member")),
            }),
            "workspace-invitation",
          );
        },
      }),

      // Signing keys for the tokens apps/api verifies locally (D-045), and
      // the `/token` endpoint the web editor exchanges its session for.
      //
      // **The audience is what makes the token usable.** apps/api refuses a
      // token whose `aud` is not one of its resource identifiers (RFC 8707),
      // so without this a session JWT carries `aud = BETTER_AUTH_URL` and
      // every API route is unreachable — which is exactly what happened until
      // somebody tried to write an end-to-end test.
      //
      // The REST origin rather than the MCP endpoint: this is the token a
      // browser gets, and a browser calls routes. Agents get the MCP resource
      // through OAuth, and apps/api accepts both because both name the same
      // server.
      jwt({
        jwt: {
          audience: env.API_URL,
          issuer: env.BETTER_AUTH_URL,
          // 15 minutes, matching D-045. The cost of local verification is
          // that a role change waits for expiry, so this stays short and the
          // revocation record covers what cannot wait.
          expirationTime: "15m",
        },
      }),

      // The OAuth 2.1 authorization server for remote MCP. apps/api is the
      // protected resource and verifies locally (D-045).
      //
      // `resource` is the RFC 8707 resource indicator the spec requires:
      // tokens are audience-bound to our API, so one minted here cannot be
      // replayed at somebody else's MCP server.
      //
      // The consent page is ours rather than a generic OAuth screen, because
      // it has to say which *workspace* and which *role* is being granted, in
      // the product's language rather than OAuth's.
      mcp({
        resource: `${env.API_URL}/mcp`,
        // Served by this Worker, not the app (D-063): the browser an agent
        // opens may be on a machine with no editor installed, so the flow
        // cannot depend on a second deployment being reachable. See
        // `agent/page.ts`.
        loginPage: `${env.BETTER_AUTH_URL}/agent/sign-in`,
        consentPage: `${env.BETTER_AUTH_URL}/agent/consent`,

        // **This is what makes an unmodified harness able to connect at all.**
        // A coding agent is handed a URL and nothing else: it has no client ID,
        // and no human ever pastes one in. So it registers itself (RFC 7591)
        // before any user is involved, which means registration cannot require
        // a session or an initial access token. Both flags are off by default
        // and the endpoint answers `403 access_denied` until they are on — the
        // single reason a harness could not reach us.
        allowDynamicClientRegistration: true,
        allowUnauthenticatedClientRegistration: true,

        // What stops open registration from being a hole: a registered client
        // is public, holds no secret, and can do nothing until a human signs in
        // and consents. Registration mints a name, not an authority. The cost
        // is unbounded client rows, which is rate limiting's problem (below),
        // not authorization's.

        // 15 minutes (D-045), not the provider's 1-hour default. apps/api
        // verifies locally, so expiry is most of what bounds a revoked role —
        // the revocation record covers the rest.
        accessTokenExpiresIn: 900,
        // 30 days (D-045), rotated on every use.
        refreshTokenExpiresIn: 2_592_000,

        // **The claims that make an agent's token mean something.**
        //
        // `apps/api` reads `(sub, org, role)` from the token and authorizes
        // against the same role table a browser request uses (D-044). Without
        // `org` and `role` an access token reaches `crates/apiauth` as
        // `Caller { workspace_id: None, role: None }` — which that crate reads
        // as a personal context with no role to check, and permits. Correct
        // for somebody's own file, wrong for a workspace, so the workspace is
        // named in the token or the grant does not happen.
        //
        // `grant.ts` resolves this, and the consent screen renders the *same*
        // call: a screen that names one workspace while the token carries
        // another would be decoration rather than consent.
        extensions: [
          {
            claims: {
              accessToken: async ({ user, sessionId }) => {
                if (!user?.id) return {};
                const grant = await grantFor(pool, user.id, sessionId);
                return grant ? { org: grant.workspaceId, role: grant.role } : {};
              },
            },
          },
        ],
      }),

      stripePlugin({
        stripeClient,
        stripeWebhookSecret: env.STRIPE_WEBHOOK_SECRET,
        createCustomerOnSignUp: false,
        subscription: {
          enabled: true,
          plans: [
            {
              name: "team",
              priceId: env.STRIPE_SEAT_PRICE_ID,
            },
          ],
          // The quantity *is* the seat count (D-049): derived from members
          // rather than stored, so Stripe does the proration for us and there
          // is no number of our own to drift.
          getCheckoutSessionParams: async ({ subscription }) => {
            const workspace = subscription.referenceId;
            const seats = await countSeats(pool, workspace);
            return {
              params: {
                line_items: [{ price: env.STRIPE_SEAT_PRICE_ID, quantity: Math.max(seats, 1) }],
                subscription_data: { metadata: { workspace } },
              },
            };
          },
          authorizeReference: async ({ user, referenceId }: { user: { id: string }; referenceId?: string }) => {
            // Only an owner may put a workspace on a card.
            const { rows } = await pool.query<{ role: string }>(
              `SELECT role FROM member WHERE "organizationId" = $1 AND "userId" = $2`,
              [referenceId, user.id],
            );
            return rows[0]?.role === "owner";
          },
        },
        onEvent: async (event) => {
          // **The ledger runs first, and it is the idempotency boundary.**
          // Stripe retries on any non-2xx and re-sends on its own schedule, so
          // without recording the event id a retry re-applies state and sends
          // the dunning mail a second time.
          //
          // This hook is the *only* production caller of `handleStripeEvent`.
          // It was missing until a real subscription was pushed through the
          // deployed endpoint: Stripe reported 200 OK for every delivery while
          // `stripe_event` stayed empty, because better-auth answers the
          // request itself and our handler was never reached. The suite could
          // not catch it — it calls `handleStripeEvent` directly, which proves
          // the function and says nothing about whether anything invokes it.
          const outcome = await handleStripeEvent(pool, event);
          if (!outcome.applied) return;

          if (event.type === "invoice.payment_failed") {
            await onPaymentFailed(pool, send, env, event);
          }
        },
      }),
    ],
  });
}

/**
 * Reconcile seats without letting a billing hiccup fail a membership change.
 *
 * Removing somebody from a workspace must succeed even if Stripe is
 * unreachable — the alternative is a person who cannot be removed because a
 * third party is down. The quantity is reconciled from the member table, so a
 * missed sync is corrected by the next change or a replay, never lost.
 */
async function syncSeatsQuietly(pool: Pool, stripe: Stripe, organizationId: string): Promise<void> {
  try {
    await syncSeats(pool, stripe, organizationId);
  } catch (err) {
    console.error(`seat sync failed for workspace ${organizationId}: ${(err as Error).message}`);
  }
}

/**
 * Signup creates a personal workspace, in the same path that creates the user.
 *
 * Idempotent: an accepted invitation and a fresh sign-up can both land here for
 * the same user, and a second workspace would be a second thing to explain.
 */
export async function ensurePersonalWorkspace(
  pool: Pool,
  userId: string,
  name: string | null | undefined,
  email: string,
): Promise<string> {
  const existing = await pool.query<{ organizationId: string }>(
    `SELECT "organizationId" FROM member WHERE "userId" = $1 LIMIT 1`,
    [userId],
  );
  const first = existing.rows[0];
  if (first) return first.organizationId;

  const orgId = crypto.randomUUID();
  const display = personalWorkspaceName(name, email);

  // **Retried, because picking a slug is a race.** `uniqueSlug` asks whether a
  // slug is taken and the insert then takes it, and between those two steps
  // another sign-up can take it first. Two people called "Sam" signing up in
  // the same second both read "sam" as free, both insert it, and one gets a
  // 500 instead of an account.
  //
  // Measured on 2026-12-26: ten concurrent sign-ups produced one success and
  // nine `duplicate key value violates unique constraint
  // "organization_slug_key"`. The unique index is right and the check is
  // advisory — so the insert is what has to cope, by trying again rather than
  // by checking harder.
  for (let attempt = 0; attempt < SLUG_ATTEMPTS; attempt++) {
    const client = await pool.connect();
    try {
      await client.query("BEGIN");
      await client.query(
        `INSERT INTO organization (id, name, slug, "createdAt") VALUES ($1, $2, $3, now())`,
        // After the first collision, stop guessing a pretty name and take one
        // nothing can contend for. A personal workspace is addressed by id
        // everywhere that matters, and a 500 is worse than an ugly slug.
        [orgId, display, await slugCandidate(client, slugFor(display), attempt)],
      );
      await client.query(
        `INSERT INTO member (id, "organizationId", "userId", role, "createdAt")
         VALUES ($1, $2, $3, 'owner', now())`,
        [crypto.randomUUID(), orgId, userId],
      );
      await client.query("COMMIT");
      return orgId;
    } catch (err) {
      await client.query("ROLLBACK");
      if (!isSlugCollision(err) || attempt === SLUG_ATTEMPTS - 1) throw err;
    } finally {
      client.release();
    }
  }
  // Unreachable: the loop either returns or throws.
  throw new Error("could not create a personal workspace");
}

/** How many times a slug collision is worth retrying. */
const SLUG_ATTEMPTS = 3;

/** Postgres `unique_violation` on the slug index, rather than any failure. */
function isSlugCollision(err: unknown): boolean {
  const e = err as { code?: string; constraint?: string } | null;
  return e?.code === "23505" && e?.constraint === "organization_slug_key";
}

/**
 * The slug to try on this attempt.
 *
 * First attempt: the readable one, if it is free. Afterwards: a random
 * suffix, because a second contested guess is just a slower collision.
 */
async function slugCandidate(client: Queryable, base: string, attempt: number): Promise<string> {
  if (attempt === 0) return uniqueSlug(client, base);
  return `${base}-${crypto.randomUUID().slice(0, 8)}`;
}

type Queryable = { query: Pool["query"] };

async function uniqueSlug(client: Queryable, base: string): Promise<string> {
  for (let i = 0; i < 50; i++) {
    const candidate = i === 0 ? base : `${base}-${i + 1}`;
    const { rows } = await client.query(`SELECT 1 FROM organization WHERE slug = $1`, [candidate]);
    if (rows.length === 0) return candidate;
  }
  return `${base}-${crypto.randomUUID().slice(0, 8)}`;
}

async function onPaymentFailed(
  pool: Pool,
  send: Sender,
  env: Env,
  event: Stripe.Event,
): Promise<void> {
  const invoice = event.data.object as Stripe.Invoice;
  const customerId = typeof invoice.customer === "string" ? invoice.customer : invoice.customer?.id;
  if (!customerId) return;

  const { rows } = await pool.query<{ referenceId: string; name: string; email: string }>(
    `SELECT s."referenceId", o.name, u.email
       FROM subscription s
       JOIN organization o ON o.id = s."referenceId"
       JOIN member m ON m."organizationId" = o.id AND m.role = 'owner'
       JOIN "user" u ON u.id = m."userId"
      WHERE s."stripeCustomerId" = $1
      LIMIT 1`,
    [customerId],
  );
  const target = rows[0];
  if (!target) return;

  const seats = await countSeats(pool, target.referenceId);
  await sendQuietly(
    send,
    await paymentFailedEmail(target.email, {
      url: `${env.APP_URL}/billing`,
      workspaceName: target.name,
      amount: `$${seats * 5}`,
    }),
    "payment-failed",
  );
}
