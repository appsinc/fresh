/**
 * A real Postgres for each test file.
 *
 * `docker/compose.yml` runs the real thing, so it does not get mocked
 * (`AGENTS.md`, **Testing**). Each file gets its own schema rather than its
 * own database: creation is fast, teardown is one `DROP SCHEMA CASCADE`, and
 * files stay isolated enough to run in parallel.
 */

import { readdir, readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { Pool } from "pg";

const DIR = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "migrations");

export const DATABASE_URL =
  process.env.DATABASE_URL ?? "postgresql://fresh:fresh@localhost:5433/fresh";

export type TestDb = { pool: Pool; schema: string; drop: () => Promise<void> };

let counter = 0;

export async function freshDb(label: string): Promise<TestDb> {
  const schema = `t_${label.replace(/[^a-z0-9]/gi, "_").toLowerCase()}_${process.pid}_${counter++}`;

  const admin = new Pool({ connectionString: DATABASE_URL, max: 1 });
  await admin.query(`DROP SCHEMA IF EXISTS ${schema} CASCADE`);
  await admin.query(`CREATE SCHEMA ${schema}`);
  await admin.end();

  // Every connection in this pool resolves unqualified names to our schema, so
  // the migrations and the code under test need no knowledge of any of this.
  const pool = new Pool({
    connectionString: DATABASE_URL,
    max: 4,
    options: `-c search_path=${schema}`,
  });

  const names = (await readdir(DIR)).filter((n) => n.endsWith(".sql")).sort();
  for (const name of names) {
    await pool.query(await readFile(join(DIR, name), "utf8"));
  }

  return {
    pool,
    schema,
    drop: async () => {
      await pool.end();
      const cleanup = new Pool({ connectionString: DATABASE_URL, max: 1 });
      await cleanup.query(`DROP SCHEMA IF EXISTS ${schema} CASCADE`);
      await cleanup.end();
    },
  };
}

/**
 * The connection string to hand the **Worker**, as a binding would.
 *
 * The Worker builds its own pool from the binding, so it has to be pointed at
 * this file's schema or it would run against the shared one. Reclaiming those
 * pools is `db()`'s job, not this one's — see `idleTimeoutMillis` there.
 */
export function workerConnectionString(schema: string): string {
  const url = new URL(DATABASE_URL);
  url.searchParams.set("options", `-c search_path=${schema}`);
  return url.toString();
}

/** A user and a workspace: the state most other tests start from. */
export async function seedWorkspace(
  pool: Pool,
  opts: { name?: string; email?: string } = {},
): Promise<{ userId: string; orgId: string }> {
  const userId = crypto.randomUUID();
  const orgId = crypto.randomUUID();
  const email = opts.email ?? `${userId.slice(0, 8)}@example.test`;
  await pool.query(
    `INSERT INTO "user" (id, name, email, "emailVerified", "createdAt", "updatedAt")
     VALUES ($1, $2, $3, true, now(), now())`,
    [userId, opts.name ?? "Test Person", email],
  );
  await pool.query(
    `INSERT INTO organization (id, name, slug, "createdAt") VALUES ($1, $2, $3, now())`,
    [orgId, "Test workspace", `ws-${orgId.slice(0, 8)}`],
  );
  await pool.query(
    `INSERT INTO member (id, "organizationId", "userId", role, "createdAt")
     VALUES ($1, $2, $3, 'owner', now())`,
    [crypto.randomUUID(), orgId, userId],
  );
  return { userId, orgId };
}

/** Add a member in a given role. */
export async function addMember(pool: Pool, orgId: string, role: string): Promise<string> {
  const userId = crypto.randomUUID();
  await pool.query(
    `INSERT INTO "user" (id, name, email, "emailVerified", "createdAt", "updatedAt")
     VALUES ($1, $2, $3, false, now(), now())`,
    [userId, `Member ${role}`, `${userId.slice(0, 8)}@example.test`],
  );
  await pool.query(
    `INSERT INTO member (id, "organizationId", "userId", role, "createdAt")
     VALUES ($1, $2, $3, $4, now())`,
    [crypto.randomUUID(), orgId, userId, role],
  );
  return userId;
}

/** A subscription row in a given state, for the plan and webhook tests. */
export async function seedSubscription(
  pool: Pool,
  orgId: string,
  opts: { status?: string; customerId?: string; subscriptionId?: string; seats?: number } = {},
): Promise<{ customerId: string; subscriptionId: string }> {
  const customerId = opts.customerId ?? `cus_${orgId.slice(0, 10)}`;
  const subscriptionId = opts.subscriptionId ?? `sub_${orgId.slice(0, 10)}`;
  await pool.query(
    `INSERT INTO subscription
       (id, plan, "referenceId", "stripeCustomerId", "stripeSubscriptionId", status, seats)
     VALUES ($1, 'team', $2, $3, $4, $5, $6)`,
    [
      crypto.randomUUID(),
      orgId,
      customerId,
      subscriptionId,
      opts.status ?? "active",
      opts.seats ?? 1,
    ],
  );
  return { customerId, subscriptionId };
}
