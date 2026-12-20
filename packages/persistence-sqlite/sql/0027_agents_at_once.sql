-- 0027_agents_at_once: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
INSERT INTO vocab_hold_reason (word) VALUES ('machine_busy');

-- statement 2
ALTER TABLE conflict_resolutions ADD COLUMN waiting TEXT CHECK (json_valid(waiting));

-- statement 3
ALTER TABLE threads ADD COLUMN waits_for_place TEXT CHECK (waits_for_place GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z');
