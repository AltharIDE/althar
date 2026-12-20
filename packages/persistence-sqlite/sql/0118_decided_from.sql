-- 0118_decided_from: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE decisions ADD COLUMN sender_kind TEXT CHECK (sender_kind IN ('window', 'paired_device', 'socket', 'command_line', 'internal'));

-- statement 2
ALTER TABLE decisions ADD COLUMN sender_device_id TEXT REFERENCES devices (id);
