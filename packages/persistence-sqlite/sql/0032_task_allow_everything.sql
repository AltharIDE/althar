-- 0032_task_allow_everything: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE tasks ADD COLUMN allow_everything INTEGER NOT NULL DEFAULT 0 CHECK (allow_everything IN (0, 1));
