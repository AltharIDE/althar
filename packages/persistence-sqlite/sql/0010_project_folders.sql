-- 0010_project_folders: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE project_folders (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 4) = 'pfo_' AND length(id) = 36 AND substr(id, 5) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  device_id TEXT NOT NULL REFERENCES devices (id),
  path TEXT NOT NULL,
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  UNIQUE (device_id, path)
) STRICT;

-- statement 2
CREATE INDEX project_folders_by_project ON project_folders (project_id);

-- statement 3
ALTER TABLE repository_bindings ADD COLUMN folder TEXT;
