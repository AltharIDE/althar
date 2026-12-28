-- 0037_attached_change_sets: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE change_sets_new (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 4) = 'chg_' AND length(id) = 36 AND substr(id, 5) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  task_id TEXT NOT NULL,
  run_id TEXT,
  state TEXT NOT NULL REFERENCES vocab_change_set_state (word),
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  FOREIGN KEY (task_id, project_id) REFERENCES tasks (id, project_id),
  FOREIGN KEY (run_id, project_id) REFERENCES runs (id, project_id),
  UNIQUE (id, project_id)
) STRICT;

-- statement 2
INSERT INTO change_sets_new SELECT * FROM change_sets;

-- statement 3
DROP TABLE change_sets;

-- statement 4
ALTER TABLE change_sets_new RENAME TO change_sets;

-- statement 5
CREATE INDEX change_sets_by_task ON change_sets (task_id);
