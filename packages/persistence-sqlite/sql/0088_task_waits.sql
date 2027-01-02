-- 0088_task_waits: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE task_waits (
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    on_task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL,
    PRIMARY KEY (task_id, on_task_id),
    CHECK (task_id <> on_task_id)
  ) STRICT;

-- statement 2
CREATE INDEX task_waits_on ON task_waits(on_task_id);
