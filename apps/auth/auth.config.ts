/**
 * The auth instance, for the better-auth CLI only.
 *
 * The Worker builds its own from the request's `env` (`src/auth.ts`); the CLI
 * needs a module-level export to read the schema from. Nothing imports this at
 * runtime, and the credentials here are placeholders — the CLI never connects
 * for `generate`.
 */

import { Pool } from "pg";
import { createAuth } from "./src/auth";
import type { Env } from "./src/env";

const env = {
  DB: { connectionString: process.env.DATABASE_URL ?? "postgresql://canvas:canvas@localhost:5433/canvas" },
  BETTER_AUTH_SECRET: process.env.BETTER_AUTH_SECRET ?? "cli-placeholder-secret-32-characters",
  BETTER_AUTH_URL: "http://localhost:8787",
  GITHUB_CLIENT_ID: "cli",
  GITHUB_CLIENT_SECRET: "cli",
  GOOGLE_CLIENT_ID: "cli",
  GOOGLE_CLIENT_SECRET: "cli",
  STRIPE_SECRET_KEY: "sk_test_cli",
  STRIPE_WEBHOOK_SECRET: "whsec_cli",
  STRIPE_SEAT_PRICE_ID: "price_cli",
  RESEND_API_KEY: "re_cli",
  EMAIL_FROM: "CANVAS <hello@example.test>",
  APP_URL: "http://localhost:5173",
  API_URL: "http://localhost:8788",
} satisfies Env;

export const auth = createAuth(env, {
  pool: new Pool({ connectionString: env.DB.connectionString }),
  sender: async () => ({ ok: true, id: "cli" }),
  stripeClient: {} as never,
});
