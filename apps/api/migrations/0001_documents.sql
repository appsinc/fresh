-- The product tables. apps/api owns every one of them and its own migrations.
--
-- It reads the membership tables (user, organization, member) to authorize and
-- writes none of them — two writers to one database collide the first time
-- nobody is watching, and the collision is silent. `cargo xtask check` fails
-- the build if a write against an auth table appears here or in the source.
--
-- Column naming follows apps/auth's, which is better-auth's camelCase, because
-- these tables join against those on every authorization query and one
-- convention per database is worth more than either convention.

CREATE TABLE IF NOT EXISTS folder (
  id             TEXT PRIMARY KEY,
  -- Exactly one owner, and exactly one shape of owner (D-046). A workspace
  -- folder has "workspaceId"; a personal one has "ownerId". Never both.
  "workspaceId"  TEXT REFERENCES organization(id) ON DELETE CASCADE,
  "ownerId"      TEXT REFERENCES "user"(id) ON DELETE CASCADE,
  "parentId"     TEXT REFERENCES folder(id) ON DELETE CASCADE,
  name           TEXT NOT NULL,
  "createdAt"    TIMESTAMPTZ NOT NULL DEFAULT now(),
  "updatedAt"    TIMESTAMPTZ NOT NULL DEFAULT now(),
  "deletedAt"    TIMESTAMPTZ,
  CONSTRAINT folder_one_owner CHECK (
    ("workspaceId" IS NOT NULL) <> ("ownerId" IS NOT NULL)
  )
);
CREATE INDEX IF NOT EXISTS folder_workspace_idx ON folder("workspaceId") WHERE "deletedAt" IS NULL;
CREATE INDEX IF NOT EXISTS folder_owner_idx ON folder("ownerId") WHERE "deletedAt" IS NULL;

CREATE TABLE IF NOT EXISTS file (
  id             TEXT PRIMARY KEY,
  -- Same rule as folder, and the reason D-046 was worth getting right: moving
  -- a file between workspaces is this column changing, not a migration.
  "workspaceId"  TEXT REFERENCES organization(id) ON DELETE CASCADE,
  "ownerId"      TEXT REFERENCES "user"(id) ON DELETE CASCADE,
  "folderId"     TEXT REFERENCES folder(id) ON DELETE SET NULL,
  name           TEXT NOT NULL,
  -- The Durable Object name holding the live CRDT. Stable for the file's life,
  -- so renaming or moving never strands the document.
  "documentId"   TEXT NOT NULL UNIQUE,
  "createdBy"    TEXT NOT NULL REFERENCES "user"(id),
  "createdAt"    TIMESTAMPTZ NOT NULL DEFAULT now(),
  "updatedAt"    TIMESTAMPTZ NOT NULL DEFAULT now(),
  -- Soft delete. A design tool that hard-deletes on a misclick is one nobody
  -- trusts twice, and trust is most of what we are selling.
  "deletedAt"    TIMESTAMPTZ,
  CONSTRAINT file_one_owner CHECK (
    ("workspaceId" IS NOT NULL) <> ("ownerId" IS NOT NULL)
  )
);
CREATE INDEX IF NOT EXISTS file_workspace_idx ON file("workspaceId") WHERE "deletedAt" IS NULL;
CREATE INDEX IF NOT EXISTS file_owner_idx ON file("ownerId") WHERE "deletedAt" IS NULL;
CREATE INDEX IF NOT EXISTS file_folder_idx ON file("folderId") WHERE "deletedAt" IS NULL;

CREATE TABLE IF NOT EXISTS share_link (
  id          TEXT PRIMARY KEY,
  "fileId"    TEXT NOT NULL REFERENCES file(id) ON DELETE CASCADE,
  -- The public token in the URL. Not the row id: revoking a link and issuing a
  -- new one must not reuse an identifier somebody still has in a chat message.
  token       TEXT NOT NULL UNIQUE,
  "createdBy" TEXT NOT NULL REFERENCES "user"(id),
  -- Argon2 or similar, never the password itself (D-66's password gate).
  "passwordHash" TEXT,
  "allowCopy" BOOLEAN NOT NULL DEFAULT FALSE,
  "showComments" BOOLEAN NOT NULL DEFAULT TRUE,
  "expiresAt" TIMESTAMPTZ,
  "revokedAt" TIMESTAMPTZ,
  "createdAt" TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS share_link_file_idx ON share_link("fileId");

CREATE TABLE IF NOT EXISTS comment (
  id          TEXT PRIMARY KEY,
  "fileId"    TEXT NOT NULL REFERENCES file(id) ON DELETE CASCADE,
  -- Threads are a parent pointer, not a separate table: a reply is a comment.
  "parentId"  TEXT REFERENCES comment(id) ON DELETE CASCADE,
  "authorId"  TEXT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
  -- The node the comment is pinned to, and where on it. Null for a file-level
  -- comment, which is what a reply inherits.
  "nodeId"    TEXT,
  body        TEXT NOT NULL,
  -- "via MCP" in D-49: an agent's reply is attributed, never anonymous.
  "viaAgent"  BOOLEAN NOT NULL DEFAULT FALSE,
  "resolvedAt" TIMESTAMPTZ,
  "resolvedBy" TEXT REFERENCES "user"(id),
  "createdAt" TIMESTAMPTZ NOT NULL DEFAULT now(),
  "updatedAt" TIMESTAMPTZ NOT NULL DEFAULT now(),
  "deletedAt" TIMESTAMPTZ
);
CREATE INDEX IF NOT EXISTS comment_file_idx ON comment("fileId") WHERE "deletedAt" IS NULL;
CREATE INDEX IF NOT EXISTS comment_parent_idx ON comment("parentId");

-- What a workspace has used, for the caps in 0002-business-model.md. Written
-- by apps/api, read by apps/auth for billing — the one direction that crosses,
-- and it crosses read-only in that direction too.
CREATE TABLE IF NOT EXISTS usage (
  "workspaceId" TEXT PRIMARY KEY REFERENCES organization(id) ON DELETE CASCADE,
  "fileCount"   INTEGER NOT NULL DEFAULT 0,
  "storageBytes" BIGINT NOT NULL DEFAULT 0,
  "updatedAt"   TIMESTAMPTZ NOT NULL DEFAULT now()
);
