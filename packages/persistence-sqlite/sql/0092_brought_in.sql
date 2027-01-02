-- 0092_brought_in: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE vocab_other_tool (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 2
INSERT INTO vocab_other_tool (word) VALUES ('conductor'), ('orca'), ('t_three_code'), ('paradev'), ('cursor'), ('codex'), ('claude_code'), ('hand');

-- statement 3
CREATE TABLE vocab_brought_kind (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 4
INSERT INTO vocab_brought_kind (word) VALUES ('worktree'), ('setup'), ('conversation');

-- statement 5
ALTER TABLE workspaces ADD COLUMN made_by TEXT REFERENCES vocab_other_tool (word);

-- statement 6
CREATE TABLE brought_in (
    project_id TEXT NOT NULL REFERENCES projects (id),
    key TEXT NOT NULL CHECK (length(key) > 0),
    kind TEXT NOT NULL REFERENCES vocab_brought_kind (word),
    tool TEXT NOT NULL REFERENCES vocab_other_tool (word),
    task_id TEXT REFERENCES tasks (id),
    binding_id TEXT REFERENCES repository_bindings (id),
    created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
    PRIMARY KEY (project_id, key),
    CHECK ((kind = 'setup') = (task_id IS NULL))
  ) STRICT;

-- statement 7
CREATE INDEX brought_in_task ON brought_in (task_id) WHERE task_id IS NOT NULL;
