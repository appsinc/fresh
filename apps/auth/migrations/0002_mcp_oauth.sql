-- The OAuth 2.1 authorization server for remote MCP (@better-auth/mcp).
--
-- apps/auth issues; apps/api verifies locally from the token's claims and
-- never calls here on a request path (D-045).

CREATE TABLE IF NOT EXISTS oauth_application (
  id              TEXT PRIMARY KEY,
  name            TEXT NOT NULL,
  icon            TEXT,
  metadata        TEXT,
  client_id       TEXT NOT NULL UNIQUE,
  client_secret   TEXT,
  redirect_u_r_ls TEXT NOT NULL,
  type            TEXT NOT NULL,
  disabled        BOOLEAN NOT NULL DEFAULT FALSE,
  user_id         TEXT REFERENCES "user"(id) ON DELETE CASCADE,
  created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS oauth_access_token (
  id                        TEXT PRIMARY KEY,
  access_token              TEXT NOT NULL UNIQUE,
  refresh_token             TEXT UNIQUE,
  access_token_expires_at   TIMESTAMPTZ NOT NULL,
  refresh_token_expires_at  TIMESTAMPTZ,
  client_id                 TEXT NOT NULL,
  user_id                   TEXT REFERENCES "user"(id) ON DELETE CASCADE,
  scopes                    TEXT,
  created_at                TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at                TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS oauth_access_token_user_id_idx ON oauth_access_token(user_id);

CREATE TABLE IF NOT EXISTS oauth_consent (
  id         TEXT PRIMARY KEY,
  client_id  TEXT NOT NULL,
  user_id    TEXT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
  scopes     TEXT NOT NULL,
  consent_given BOOLEAN NOT NULL DEFAULT FALSE,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (client_id, user_id)
);

-- Revocation that must not wait for a token to expire (D-045): removing a
-- member, deleting a workspace. apps/api checks this alongside the signature,
-- which is what lets access tokens be verified locally and still be revocable.
CREATE TABLE IF NOT EXISTS revocation (
  id          TEXT PRIMARY KEY,
  -- 'user' or 'organization'
  subject_type TEXT NOT NULL,
  subject_id   TEXT NOT NULL,
  -- Tokens issued before this instant are refused.
  revoked_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
  reason       TEXT,
  UNIQUE (subject_type, subject_id)
);
