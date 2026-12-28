-- 0073_review_trust: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE workspaces ADD COLUMN trust TEXT CHECK (trust IN ('safe', 'full'));
