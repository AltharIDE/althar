-- 0124_change_causes: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE change_log_causes (
    -- The change, by its cursor in change_log.
    cursor INTEGER PRIMARY KEY,
    -- Who made it: the person, an agent by its actor, or Althar.
    actor_id TEXT NOT NULL CHECK (substr(actor_id, 1, 4) = 'act_' AND length(actor_id) = 36 AND substr(actor_id, 5) NOT GLOB '*[^0-9a-f]*'),
    -- The command that caused it, where one did.
    command_id TEXT CHECK (substr(command_id, 1, 4) = 'cmd_' AND length(command_id) = 36 AND substr(command_id, 5) NOT GLOB '*[^0-9a-f]*')
  ) STRICT;

-- statement 2
INSERT INTO vocab_aggregate_type (word) VALUES ('model_preference'), ('preset'), ('client_device');
