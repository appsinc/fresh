/**
 * Telling a workspace's open dashboards that something here changed (D-098).
 *
 * Members, invitations and the plan are this app's tables (D-027), so this is
 * the only app that knows when they move. The Durable Object that fans the
 * news out lives in `apps/api`, reached over a **service binding** and never
 * over public HTTPS (D-031).
 *
 * # It never fails the caller
 *
 * Every function here swallows its error and logs. The write has already
 * happened and the person who made it is entitled to their answer; failing an
 * invitation because a notification did not land would turn "your colleague
 * sees it a few seconds late" into "the invitation appeared to fail", which
 * is worse in every way. The cost of a dropped bell is one manual refresh,
 * which is exactly where the product was before any of this existed.
 */

import type { Env } from "./env";

/** Which slice of the dashboard to refetch. Matches `apps/api`'s `Kind`. */
export type Slice = "team" | "billing";

/**
 * Ring the workspace's bell.
 *
 * `workspaceId` is the organization id, which is what `apps/api` names the
 * room by, so both apps address the same object without either holding a map.
 */
export async function changed(env: Env, workspaceId: string, kind: Slice): Promise<void> {
  if (!env.FRESH_API) return;
  try {
    const response = await env.FRESH_API.fetch(
      new Request(`https://api/internal/workspace/${encodeURIComponent(workspaceId)}/changed`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ type: "changed", kind }),
      }),
    );
    if (!response.ok) {
      console.error(`workspace fan-out refused (${workspaceId}): ${response.status}`);
    }
  } catch (error) {
    console.error(`workspace fan-out failed (${workspaceId}): ${String(error)}`);
  }
}
