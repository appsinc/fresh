/**
 * Postgres, through Hyperdrive in production and Docker locally (D-029).
 *
 * **One pool per request, not one per isolate.** This used to cache a `Pool`
 * in a module-level variable, which is the obvious thing to write and is wrong
 * on Workers: a pooled TCP socket opened while serving request A cannot be
 * used while serving request B, and the runtime kills the second request with
 *
 *     Error: The Workers runtime canceled this request because it detected
 *     that your Worker's code had hung and would never generate a response.
 *
 * The symptom is alternating: the first request opens a connection and
 * succeeds, the next is handed that same connection back from the pool and
 * dies, the one after opens a fresh one and succeeds. Measured on 2026-12-26
 * against `wrangler dev` and real Postgres — sign-up returned 200, 500, 200
 * for three identical requests.
 *
 * **Why no test caught it.** Every test in `apps/auth/tests` injects its own
 * pool through `AuthDeps`, so this function — the only one the deployed Worker
 * ever calls — had no coverage at all. 142 passing tests and the real path was
 * never executed once. `apps/api/tests/live.rs` now drives the Worker over
 * HTTP, which is the only place this could have been seen.
 *
 * Constructing a pool per request is cheap and is what Hyperdrive is for: it
 * holds the real pool on its side, so ours is a handle rather than a resource
 * worth hoarding. Connections are closed by the runtime when the request's I/O
 * context ends.
 *
 * `max: 1` for the same reason. A per-request pool has one request to serve,
 * so a larger ceiling cannot help it — it can only multiply sockets under
 * concurrency, which is how ten parallel sign-ups turned into fifty
 * connections and timed out.
 */

import { Pool } from "pg";
import type { Env } from "./env";

export function db(env: Env): Pool {
  // Deliberately not memoised. See above — the cache was the bug.
  return new Pool({
    connectionString: env.FRESH_DB.connectionString,
    max: 1,
    // **A per-request pool has to let go of its connection by itself.**
    // On Workers the runtime closes it when the request's I/O context ends,
    // so this changes nothing there. Under Node — which is where the tests
    // drive the real Worker — nothing ends the context, so every request
    // leaked one idle connection and a sixty-request flow ran Postgres out of
    // clients partway through. That surfaced as a 500 from whatever endpoint
    // happened to be next, which reads as a broken route rather than an
    // exhausted database, and cost an hour of reading a correct handler.
    //
    // One second, because the pool is already finished with the connection by
    // the time anything is waiting on it. Note this is the *client* closing an
    // idle socket: Postgres killing it instead (`idle_session_timeout`) also
    // frees the slot, but arrives as an error event on a pool nobody is
    // holding, which is how one fix turned into fifty-six unhandled errors.
    idleTimeoutMillis: 1_000,
  });
}

/** Tests make and discard pools; isolates do not. */
export function poolFor(connectionString: string): Pool {
  return new Pool({ connectionString, max: 5 });
}
