-- 0119_helper_asks: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE helpers ADD COLUMN asks INTEGER NOT NULL DEFAULT 0 CHECK (asks >= 0);

-- statement 2
ALTER TABLE helpers ADD COLUMN asked_at TEXT CHECK (asked_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z');

-- statement 3
ALTER TABLE helpers ADD COLUMN let_go_at TEXT CHECK (let_go_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z');

-- statement 4
ALTER TABLE helpers ADD COLUMN unanswered TEXT;

-- statement 5
UPDATE helpers SET let_go_at = coalesce(ended_at, started_at) WHERE state <> 'working';
