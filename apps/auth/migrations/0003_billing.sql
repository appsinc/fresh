-- Stripe subscriptions, per editor seat (D-049).
--
-- Plan state lives here because authorization reads it on every request and
-- must never call Stripe to decide what somebody may do — that would put a
-- third-party outage inside our auth path.
--
-- The seat *count* is deliberately absent. It is derived from `member`
-- (D-049); a stored count is a second source of truth, and here the drift is
-- money.

CREATE TABLE IF NOT EXISTS subscription (
  id                   TEXT PRIMARY KEY,
  -- The workspace. One subscription per workspace.
  reference_id         TEXT NOT NULL REFERENCES organization(id) ON DELETE CASCADE,
  stripe_customer_id   TEXT,
  stripe_subscription_id TEXT UNIQUE,
  plan                 TEXT NOT NULL DEFAULT 'team',
  -- Stripe's own status, stored verbatim: active, past_due, canceled,
  -- incomplete, trialing, unpaid.
  status               TEXT NOT NULL DEFAULT 'incomplete',
  period_start         TIMESTAMPTZ,
  period_end           TIMESTAMPTZ,
  cancel_at_period_end BOOLEAN NOT NULL DEFAULT FALSE,
  seats                INTEGER NOT NULL DEFAULT 0,
  created_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (reference_id)
);
CREATE INDEX IF NOT EXISTS subscription_customer_idx ON subscription(stripe_customer_id);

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
-- whole stream rather than only the events we happen to still have rows for.
ALTER TABLE subscription
  ADD COLUMN IF NOT EXISTS last_event_at TIMESTAMPTZ;
