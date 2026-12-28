-- 0077_helper_copies: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE helpers ADD COLUMN copy_path TEXT;

-- statement 2
ALTER TABLE helpers ADD COLUMN snapshot TEXT;

-- statement 3
ALTER TABLE helpers ADD COLUMN writes INTEGER NOT NULL DEFAULT 0 CHECK (writes IN (0, 1));

-- statement 4
ALTER TABLE helpers ADD COLUMN kept_ref TEXT;
