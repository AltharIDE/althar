-- 0052_one_press_settles: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE one_press_settles (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    action TEXT NOT NULL CHECK (action IN ('merge', 'push', 'done', 'keep', 'resolve', 'carry_on', 'allow', 'reject')),
    unopened INTEGER NOT NULL CHECK (unopened IN (0, 1)),
    pressed_at TEXT NOT NULL
  ) STRICT;

-- statement 2
CREATE INDEX one_press_settles_by_time ON one_press_settles (pressed_at);
