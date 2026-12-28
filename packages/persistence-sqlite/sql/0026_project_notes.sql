-- 0026_project_notes: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
INSERT INTO vocab_aggregate_type (word) VALUES ('project_note');

-- statement 2
CREATE TABLE project_notes (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 5) = 'note_' AND length(id) = 37 AND substr(id, 6) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  body TEXT NOT NULL CHECK (length(trim(body)) > 0),
  created_by_actor_id TEXT NOT NULL REFERENCES actors (id),
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  dropped_by_actor_id TEXT REFERENCES actors (id),
  dropped_at TEXT CHECK (dropped_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1)
) STRICT;

-- statement 3
CREATE INDEX project_notes_kept ON project_notes (project_id) WHERE dropped_at IS NULL;
