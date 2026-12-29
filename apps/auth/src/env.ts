/**
 * The Worker's environment, and the check that it is complete.
 *
 * Validated at startup rather than at first use. A Worker that boots and then
 * fails on whichever request happens to need a missing key is the same bug
 * with a worse symptom: it surfaces as one broken feature, hours later,
 * instead of as a refusal to start.
 */

export type Env = {
  /** Postgres through Hyperdrive (D-029). Local dev points at docker/compose.yml. */
  FRESH_DB: { connectionString: string };

  BETTER_AUTH_SECRET: string;
  BETTER_AUTH_URL: string;

  GITHUB_CLIENT_ID: string;
  GITHUB_CLIENT_SECRET: string;
  GOOGLE_CLIENT_ID: string;
  GOOGLE_CLIENT_SECRET: string;

  STRIPE_SECRET_KEY: string;
  STRIPE_WEBHOOK_SECRET: string;
  /** The $5-per-editor-per-month price (D-049). */
  STRIPE_SEAT_PRICE_ID: string;

  RESEND_API_KEY: string;
  /** The sending address. No mailbox behind it. */
  EMAIL_FROM: string;
  /** Where a reply lands. A mailbox a person actually reads. */
  EMAIL_REPLY_TO: string;

  /** Where a user lands after checkout or an accepted invitation. */
  APP_URL: string;
  /** apps/api's origin. The RFC 8707 resource indicator agent tokens are bound to. */
  API_URL: string;

  /**
   * apps/api over a service binding, never over public HTTPS (D-031).
   *
   * Optional on the type because the local stack runs the two Workers
   * separately and a binding between them is not always configured. The one
   * thing it carries is a notification, so its absence costs a colleague a
   * refresh rather than breaking a write (D-098).
   */
  FRESH_API?: { fetch: (request: Request) => Promise<Response> };
};

/** Every key that must be present and non-empty for the Worker to serve. */
const REQUIRED = [
  "BETTER_AUTH_SECRET",
  "BETTER_AUTH_URL",
  "GITHUB_CLIENT_ID",
  "GITHUB_CLIENT_SECRET",
  "GOOGLE_CLIENT_ID",
  "GOOGLE_CLIENT_SECRET",
  "STRIPE_SECRET_KEY",
  "STRIPE_WEBHOOK_SECRET",
  "STRIPE_SEAT_PRICE_ID",
  "RESEND_API_KEY",
  "EMAIL_FROM",
  "EMAIL_REPLY_TO",
  "APP_URL",
  "API_URL",
] as const satisfies readonly (keyof Env)[];

export class MissingEnvError extends Error {
  constructor(readonly missing: string[]) {
    super(
      `apps/auth is missing ${missing.length} required environment ${
        missing.length === 1 ? "variable" : "variables"
      }: ${missing.join(", ")}. ` +
        `Copy .dev.vars.example to .dev.vars and fill them in.`,
    );
    this.name = "MissingEnvError";
  }
}

/**
 * Names everything missing at once.
 *
 * Reporting the first missing key turns filling in twelve of them into twelve
 * restarts.
 */
export function assertEnv(env: Partial<Env>): asserts env is Env {
  const missing: string[] = REQUIRED.filter((k) => {
    const v = env[k];
    return typeof v !== "string" || v.trim() === "";
  });
  if (!env.FRESH_DB?.connectionString) missing.unshift("FRESH_DB (Hyperdrive binding)");
  if (missing.length > 0) throw new MissingEnvError(missing);
}

/** The required keys, for the test that `.dev.vars.example` stays in step. */
export const REQUIRED_KEYS: readonly string[] = REQUIRED;
