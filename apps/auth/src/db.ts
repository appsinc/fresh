/**
 * Postgres, through Hyperdrive in production and Docker locally (D-029).
 *
 * One pool per Worker isolate. Hyperdrive already pools on its side, so a
 * small local pool is enough — the thing it buys us is not connection reuse
 * across requests but not paying TLS setup inside one.
 */

import { Pool } from "pg";
import type { Env } from "./env";

let pool: Pool | undefined;

export function db(env: Env): Pool {
  if (!pool) {
    pool = new Pool({ connectionString: env.DB.connectionString, max: 5 });
  }
  return pool;
}

/** Tests make and discard pools; isolates do not. */
export function poolFor(connectionString: string): Pool {
  return new Pool({ connectionString, max: 5 });
}
