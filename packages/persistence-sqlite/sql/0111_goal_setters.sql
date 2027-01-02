-- 0111_goal_setters: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE thread_goals ADD COLUMN set_by TEXT CHECK (set_by IN ('window', 'paired_device', 'socket'));
