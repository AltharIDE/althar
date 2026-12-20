-- 0019_run_commands: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE repository_bindings ADD COLUMN run_command TEXT;

-- statement 2
ALTER TABLE repository_bindings ADD COLUMN run_setup TEXT;

-- statement 3
INSERT INTO vocab_process_purpose (word) VALUES ('run');

-- statement 4
INSERT INTO vocab_thread_item_kind (word) VALUES ('run');
