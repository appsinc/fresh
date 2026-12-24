/**
 * `bun run migrate` — apply migrations to DATABASE_URL.
 *
 * Dev and test only. Production migrations run from CI against Hyperdrive's
 * origin, never from a Worker: a Worker that migrates on boot races itself
 * across isolates.
 */

import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { Pool } from "pg";
import { loadMigrations, migrate } from "../src/db/migrate";

const url = process.env.DATABASE_URL ?? "postgresql://canvas:canvas@localhost:5433/canvas";
const dir = join(dirname(fileURLToPath(import.meta.url)), "..", "migrations");

const pool = new Pool({ connectionString: url });
try {
  const applied = await migrate(pool, await loadMigrations(dir));
  console.log(
    applied.length === 0
      ? "migrations: already up to date"
      : `migrations applied:\n  ${applied.join("\n  ")}`,
  );
} finally {
  await pool.end();
}
