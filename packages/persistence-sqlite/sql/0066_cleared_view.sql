-- 0066_cleared_view: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE threads ADD COLUMN view_from INTEGER CHECK (view_from >= 1);

-- statement 2
ALTER TABLE threads ADD COLUMN earlier_shown INTEGER NOT NULL DEFAULT 0 CHECK (earlier_shown IN (0, 1));

-- statement 3
CREATE INDEX setting_changes_by_item ON setting_changes(item_id) WHERE item_id IS NOT NULL;
