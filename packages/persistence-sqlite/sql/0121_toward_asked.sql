-- 0121_toward_asked: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE workspaces ADD COLUMN toward_asked TEXT;

-- statement 2
ALTER TABLE workspaces ADD COLUMN toward_asked_id TEXT;

-- statement 3
ALTER TABLE workspaces ADD COLUMN toward_opening INTEGER NOT NULL DEFAULT 0 CHECK (toward_opening IN (0, 1));
