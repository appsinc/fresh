/**
 * Migrations, applied in filename order inside a transaction each.
 *
 * `apps/auth` owns its migrations and `apps/api` owns its own
 * (0014-system-design.md). Deliberately not a framework: the requirement is
 * that an empty database reaches the current schema and that applying twice
 * is a no-op, and that is a `for` loop and a ledger table.
 */

import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import type { Pool } from "pg";

const LEDGER = `
  CREATE TABLE IF NOT EXISTS schema_migration (
    name       TEXT PRIMARY KEY,
    applied_at TIMESTAMPTZ NOT NULL DEFAULT now()
  )
`;

export type Migration = { name: string; sql: string };

export async function loadMigrations(dir: string): Promise<Migration[]> {
  const names = (await readdir(dir)).filter((n) => n.endsWith(".sql")).sort();
  return Promise.all(
    names.map(async (name) => ({
      name,
      sql: await readFile(join(dir, name), "utf8"),
    })),
  );
}

/** Returns the names actually applied by this call. */
export async function migrate(pool: Pool, migrations: Migration[]): Promise<string[]> {
  await pool.query(LEDGER);
  const { rows } = await pool.query<{ name: string }>("SELECT name FROM schema_migration");
  const done = new Set(rows.map((r) => r.name));
  const applied: string[] = [];

  for (const m of migrations) {
    if (done.has(m.name)) continue;
    const client = await pool.connect();
    try {
      // Each migration is one transaction: a half-applied migration is worse
      // than an unapplied one, because the next run starts from a schema
      // nobody has ever described.
      await client.query("BEGIN");
      await client.query(m.sql);
      await client.query("INSERT INTO schema_migration (name) VALUES ($1)", [m.name]);
      await client.query("COMMIT");
      applied.push(m.name);
    } catch (err) {
      await client.query("ROLLBACK");
      throw new Error(`migration ${m.name} failed: ${(err as Error).message}`, { cause: err });
    } finally {
      client.release();
    }
  }
  return applied;
}
