-- 0033_runnables: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE runnables (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 5) = 'rnbl_' AND length(id) = 37 AND substr(id, 6) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  binding_id TEXT NOT NULL,
  name TEXT CHECK (name IS NULL OR length(trim(name)) > 0),
  command TEXT CHECK (command IS NULL OR length(trim(command)) > 0),
  position INTEGER NOT NULL CHECK (position >= 0),
  kept_by_actor_id TEXT REFERENCES actors (id),
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  dropped_by_actor_id TEXT REFERENCES actors (id),
  dropped_at TEXT CHECK (dropped_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  FOREIGN KEY (binding_id, project_id) REFERENCES repository_bindings (id, project_id)
) STRICT;

-- statement 2
CREATE INDEX runnables_kept ON runnables (project_id, position) WHERE dropped_at IS NULL;

-- statement 3
INSERT INTO runnables (id, project_id, binding_id, position, created_at)
    SELECT 'rnbl_' || lower(hex(randomblob(16))), b.project_id, b.id,
      (SELECT count(*) FROM repository_bindings o
        WHERE o.project_id = b.project_id AND o.detached_at IS NULL
          AND (o.created_at < b.created_at OR (o.created_at = b.created_at AND o.rowid < b.rowid))),
      strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM repository_bindings b WHERE b.detached_at IS NULL;
