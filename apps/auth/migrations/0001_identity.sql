-- better-auth core and the organization plugin.
--
-- apps/auth owns every table in this file. apps/api reads the membership
-- tables and writes none of them — two writers to one database collide the
-- first time nobody is watching (0014-system-design.md).
--
-- "organization" is the schema's word and better-auth's word. The interface
-- says "workspace" (D-048) and never this.

CREATE TABLE IF NOT EXISTS "user" (
  id             TEXT PRIMARY KEY,
  name           TEXT NOT NULL,
  email          TEXT NOT NULL UNIQUE,
  email_verified BOOLEAN NOT NULL DEFAULT FALSE,
  image          TEXT,
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS session (
  id         TEXT PRIMARY KEY,
  user_id    TEXT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
  token      TEXT NOT NULL UNIQUE,
  expires_at TIMESTAMPTZ NOT NULL,
  ip_address TEXT,
  user_agent TEXT,
  -- The workspace this session is currently acting in. A user belongs to
  -- several (D-046), so "which one" is session state, not user state.
  active_organization_id TEXT,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS session_user_id_idx ON session(user_id);

CREATE TABLE IF NOT EXISTS account (
  id                      TEXT PRIMARY KEY,
  user_id                 TEXT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
  account_id              TEXT NOT NULL,
  provider_id             TEXT NOT NULL,
  access_token            TEXT,
  refresh_token           TEXT,
  access_token_expires_at TIMESTAMPTZ,
  refresh_token_expires_at TIMESTAMPTZ,
  scope                   TEXT,
  id_token                TEXT,
  password                TEXT,
  created_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
  -- One provider account links to one user. Without this, a repeated OAuth
  -- callback silently creates a second account row for the same identity.
  UNIQUE (provider_id, account_id)
);
CREATE INDEX IF NOT EXISTS account_user_id_idx ON account(user_id);

CREATE TABLE IF NOT EXISTS verification (
  id         TEXT PRIMARY KEY,
  identifier TEXT NOT NULL,
  value      TEXT NOT NULL,
  expires_at TIMESTAMPTZ NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS verification_identifier_idx ON verification(identifier);

-- A workspace (D-046, D-048).
CREATE TABLE IF NOT EXISTS organization (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  slug       TEXT NOT NULL UNIQUE,
  logo       TEXT,
  metadata   TEXT,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS member (
  id              TEXT PRIMARY KEY,
  organization_id TEXT NOT NULL REFERENCES organization(id) ON DELETE CASCADE,
  user_id         TEXT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
  role            TEXT NOT NULL,
  created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
  -- One membership per person per workspace. The seat count is derived from
  -- this table (D-049), so a duplicate row is a duplicate charge.
  UNIQUE (organization_id, user_id)
);
CREATE INDEX IF NOT EXISTS member_user_id_idx ON member(user_id);

CREATE TABLE IF NOT EXISTS invitation (
  id              TEXT PRIMARY KEY,
  organization_id TEXT NOT NULL REFERENCES organization(id) ON DELETE CASCADE,
  email           TEXT NOT NULL,
  role            TEXT,
  status          TEXT NOT NULL DEFAULT 'pending',
  expires_at      TIMESTAMPTZ NOT NULL,
  inviter_id      TEXT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
  created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
-- Looked up by email at sign-up, so an invitation to an address with no
-- account yet survives and is accepted the moment the account exists (D-046).
CREATE INDEX IF NOT EXISTS invitation_email_idx ON invitation(lower(email));
CREATE INDEX IF NOT EXISTS invitation_organization_id_idx ON invitation(organization_id);
