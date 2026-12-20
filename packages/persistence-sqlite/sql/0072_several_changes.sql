-- 0072_several_changes: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE vocab_workspace_kind (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 2
INSERT INTO vocab_workspace_kind (word) VALUES ('worktree'), ('checkout'), ('copy');

-- statement 3
INSERT INTO vocab_workspace_state (word) VALUES ('away');

-- statement 4
CREATE TABLE workspaces_new (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 3) = 'ws_' AND length(id) = 35 AND substr(id, 4) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  task_id TEXT NOT NULL,
  binding_id TEXT NOT NULL,
  device_id TEXT NOT NULL REFERENCES devices (id),
  access TEXT NOT NULL REFERENCES vocab_repository_access (word),
  path TEXT NOT NULL,
  base_ref TEXT NOT NULL,
  base_commit TEXT CHECK (length(base_commit) IN (40, 64) AND base_commit NOT GLOB '*[^0-9a-f]*'),
  branch TEXT NOT NULL,
  state TEXT NOT NULL REFERENCES vocab_workspace_state (word),
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  cleaned_at TEXT CHECK (cleaned_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  setup TEXT CHECK (json_valid(setup)),
  branched_at TEXT CHECK (branched_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  kind TEXT REFERENCES vocab_workspace_kind (word),
  returns_to TEXT,
  returned_at TEXT CHECK (returned_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  toward TEXT,
  held_at TEXT CHECK (held_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  name TEXT,
  reviewing TEXT,
  moving_to TEXT CHECK (moving_to IN ('worktree', 'checkout')),
  FOREIGN KEY (task_id, project_id) REFERENCES tasks (id, project_id),
  FOREIGN KEY (binding_id, project_id) REFERENCES repository_bindings (id, project_id),
  UNIQUE (id, project_id)
) STRICT;

-- statement 5
INSERT INTO workspaces_new (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state,
    created_at, cleaned_at, revision, setup, branched_at, kind, returns_to, returned_at, toward, held_at)
  SELECT id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state,
    created_at, cleaned_at, revision, setup, branched_at, kind, returns_to, returned_at, toward, held_at FROM workspaces;

-- statement 6
DROP TABLE workspaces;

-- statement 7
ALTER TABLE workspaces_new RENAME TO workspaces;

-- statement 8
UPDATE workspaces SET reviewing = (
    SELECT x.url FROM external_links x WHERE x.task_id = workspaces.task_id AND x.kind = 'review' ORDER BY x.created_at LIMIT 1)
  WHERE access = 'read';

-- statement 9
CREATE UNIQUE INDEX workspaces_one_per_branch ON workspaces (task_id, binding_id, device_id, branch) WHERE reviewing IS NULL;

-- statement 10
CREATE UNIQUE INDEX workspaces_one_per_review ON workspaces (task_id, binding_id, device_id, reviewing) WHERE reviewing IS NOT NULL;

-- statement 11
CREATE INDEX workspaces_by_task ON workspaces (task_id);
