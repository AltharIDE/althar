-- 0100_setups_by_thread: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE INDEX thread_items_setups_by_thread ON thread_items (thread_id, sequence DESC) WHERE kind = 'setup';
