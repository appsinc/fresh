-- Our own tables. Hand-written because they are ours, and small for the same
-- reason: everything better-auth can own, it owns.

-- Revocation that must not wait for a token to expire (D-045): removing a
-- member, deleting a workspace. apps/api checks this alongside the signature,
-- which is what lets an access token be verified locally and still be
-- revocable before its 15 minutes are up.
CREATE TABLE IF NOT EXISTS revocation (
  id           TEXT PRIMARY KEY,
  -- 'user' or 'organization'
  subject_type TEXT NOT NULL,
  subject_id   TEXT NOT NULL,
  -- Tokens issued before this instant are refused.
  revoked_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
  reason       TEXT,
  UNIQUE (subject_type, subject_id)
);

-- Webhook idempotency and ordering (D-052).
--
-- Stripe delivers more than once and out of order; this is documented
-- behaviour, not an edge case. `event_id` makes a replay a no-op, and
-- `event_created` lets a late-arriving older event be discarded rather than
-- flipping a cancelled workspace back to active.
CREATE TABLE IF NOT EXISTS stripe_event (
  event_id      TEXT PRIMARY KEY,
  event_type    TEXT NOT NULL,
  event_created TIMESTAMPTZ NOT NULL,
  processed_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- The high-water mark per workspace, so ordering survives a replay of the
-- whole stream rather than only the events we still hold rows for.
ALTER TABLE subscription ADD COLUMN IF NOT EXISTS "lastEventAt" TIMESTAMPTZ;

-- One membership per person per workspace. The seat count is derived from
-- this table (D-049), so a duplicate row is a duplicate charge.
CREATE UNIQUE INDEX IF NOT EXISTS member_org_user_uniq
  ON member ("organizationId", "userId");

-- Looked up by address at sign-up, so an invitation to somebody with no
-- account yet survives and is accepted the moment the account exists (D-046).
CREATE INDEX IF NOT EXISTS invitation_email_idx ON invitation (lower(email));
