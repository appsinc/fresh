/**
 * Migrations reach the current schema from empty, and twice is a no-op.
 *
 * The todo asks for exactly this, because every other test in the suite is
 * built on it: if migrating an empty database is not reliable, nothing below
 * proves anything.
 */

import { describe, expect, it } from "vitest";
import { Pool } from "pg";
import { loadMigrations, migrate } from "../src/db/migrate";
import { DATABASE_URL } from "./support/db";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const DIR = join(dirname(fileURLToPath(import.meta.url)), "..", "migrations");

async function inSchema(name: string, fn: (pool: Pool) => Promise<void>) {
  const admin = new Pool({ connectionString: DATABASE_URL, max: 1 });
  await admin.query(`DROP SCHEMA IF EXISTS ${name} CASCADE`);
  await admin.query(`CREATE SCHEMA ${name}`);
  await admin.end();
  const pool = new Pool({ connectionString: DATABASE_URL, max: 2, options: `-c search_path=${name}` });
  try {
    await fn(pool);
  } finally {
    await pool.end();
    const cleanup = new Pool({ connectionString: DATABASE_URL, max: 1 });
    await cleanup.query(`DROP SCHEMA IF EXISTS ${name} CASCADE`);
    await cleanup.end();
  }
}

describe("migrations", () => {
  it("take an empty database to the current schema, and are idempotent", async () => {
    await inSchema(`t_migrate_${process.pid}`, async (pool) => {
      const migrations = await loadMigrations(DIR);
      expect(migrations.length).toBeGreaterThan(0);

      const first = await migrate(pool, migrations);
      expect(first).toEqual(migrations.map((m) => m.name));

      // Every table the auth contract says apps/auth owns.
      const { rows } = await pool.query<{ table_name: string }>(
        `SELECT table_name FROM information_schema.tables WHERE table_schema = current_schema()`,
      );
      const tables = new Set(rows.map((r) => r.table_name));
      for (const t of [
        "user",
        "session",
        "account",
        "verification",
        "organization",
        "member",
        "invitation",
        "oauthClient",
        "oauthAccessToken",
        "revocation",
        "subscription",
        "stripe_event",
      ]) {
        expect(tables, `missing table ${t}`).toContain(t);
      }

      // Running again must change nothing: a redeploy re-runs migrations.
      const second = await migrate(pool, migrations);
      expect(second).toEqual([]);
    });
  });

  it("refuse a duplicate membership, because a duplicate is a duplicate charge", async () => {
    await inSchema(`t_dup_${process.pid}`, async (pool) => {
      await migrate(pool, await loadMigrations(DIR));
      const userId = crypto.randomUUID();
      const orgId = crypto.randomUUID();
      await pool.query(
        `INSERT INTO "user" (id, name, email, "emailVerified", "createdAt", "updatedAt")
         VALUES ($1,'A','a@example.test',false,now(),now())`,
        [userId],
      );
      await pool.query(`INSERT INTO organization (id, name, slug, "createdAt") VALUES ($1,'W','w',now())`, [orgId]);
      await pool.query(
        `INSERT INTO member (id, "organizationId", "userId", role, "createdAt") VALUES ($1,$2,$3,'owner',now())`,
        [crypto.randomUUID(), orgId, userId],
      );
      await expect(
        pool.query(
          `INSERT INTO member (id, "organizationId", "userId", role, "createdAt") VALUES ($1,$2,$3,'admin',now())`,
          [crypto.randomUUID(), orgId, userId],
        ),
      ).rejects.toThrow();
    });
  });
});
