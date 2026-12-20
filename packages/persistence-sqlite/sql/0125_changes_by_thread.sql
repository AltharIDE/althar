-- 0125_changes_by_thread: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE INDEX change_log_of_thread ON change_log_of (thread_id, cursor) WHERE thread_id IS NOT NULL;
