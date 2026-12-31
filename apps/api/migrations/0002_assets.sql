-- Assets: one row per distinct image a workspace (or a personal space) has
-- uploaded (0045). The bytes live in R2 under `<owner id>/<name>`; this row
-- is what authorizes serving them and what the usage accounting will read.
--
-- `name` is content-addressed: the first 32 hex characters of the content's
-- SHA-256, a dot, and the extension (`crates/doc`, `assets::name_for`). The
-- same bytes uploaded twice are therefore the same row and the same R2
-- object, which is what makes upload idempotent and dedupe a no-op insert.
--
-- Owner follows file's D-046 shape: exactly one of "workspaceId"/"ownerId",
-- enforced by the same style of constraint. Uniqueness is per owner, not
-- global: two workspaces uploading the same logo each get their own row, so
-- deleting one workspace's assets can never strand another's reference.
CREATE TABLE IF NOT EXISTS asset (
  name           TEXT NOT NULL,
  "workspaceId"  TEXT REFERENCES organization(id) ON DELETE CASCADE,
  "ownerId"      TEXT REFERENCES "user"(id) ON DELETE CASCADE,
  "contentType"  TEXT NOT NULL,
  "byteSize"     BIGINT NOT NULL,
  "createdAt"    TIMESTAMPTZ NOT NULL DEFAULT now(),
  CONSTRAINT asset_one_owner CHECK (
    ("workspaceId" IS NOT NULL) <> ("ownerId" IS NOT NULL)
  )
);
-- Two partial unique indexes rather than a primary key, because a PK cannot
-- span nullable columns and exactly one of the two owner columns is null on
-- every row. A targetless ON CONFLICT DO NOTHING uses whichever one applies.
CREATE UNIQUE INDEX IF NOT EXISTS asset_workspace_name
  ON asset("workspaceId", name) WHERE "workspaceId" IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS asset_owner_name
  ON asset("ownerId", name) WHERE "ownerId" IS NOT NULL;
