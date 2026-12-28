-- 0024_conflict_resolutions: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE vocab_conflict_resolution_state (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 2
INSERT INTO vocab_conflict_resolution_state (word) VALUES ('resolving'), ('checking'), ('resolved'), ('failed');

-- statement 3
INSERT INTO vocab_aggregate_type (word) VALUES ('conflict_resolution');

-- statement 4
CREATE TABLE conflict_resolutions (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 5) = 'cres_' AND length(id) = 37 AND substr(id, 6) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  task_id TEXT NOT NULL,
  pull_request_url TEXT,
  conflicts TEXT NOT NULL CHECK (json_valid(conflicts)),
  attempt INTEGER NOT NULL DEFAULT 1 CHECK (attempt >= 1),
  state TEXT NOT NULL REFERENCES vocab_conflict_resolution_state (word),
  failure TEXT,
  ended TEXT CHECK (json_valid(ended)),
  pushed_head TEXT,
  asked_sequence INTEGER CHECK (asked_sequence >= 1),
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  updated_at TEXT NOT NULL CHECK (updated_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  settled_at TEXT CHECK (settled_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  FOREIGN KEY (task_id, project_id) REFERENCES tasks (id, project_id),
  UNIQUE (id, project_id),
  CHECK ((state = 'failed') = (failure IS NOT NULL)),
  CHECK ((state IN ('resolving', 'checking')) = (settled_at IS NULL)),
  CHECK (state <> 'checking' OR pushed_head IS NOT NULL)
) STRICT;

-- statement 5
CREATE INDEX conflict_resolutions_by_project ON conflict_resolutions (project_id);

-- statement 6
CREATE UNIQUE INDEX conflict_resolutions_under_way ON conflict_resolutions (task_id) WHERE state IN ('resolving', 'checking');

-- statement 7
ALTER TABLE tasks ADD COLUMN resolve_conflicts INTEGER CHECK (resolve_conflicts IN (0, 1));
