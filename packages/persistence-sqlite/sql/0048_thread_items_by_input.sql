-- 0048_thread_items_by_input: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE INDEX thread_items_by_user_input ON thread_items (user_input_id) WHERE user_input_id IS NOT NULL;
