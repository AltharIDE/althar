-- 0085_turn_undo: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE INDEX turn_delivery_inputs_by_input ON turn_delivery_inputs (user_input_id, delivery_id);

-- statement 2
ALTER TABLE turn_deliveries ADD COLUMN checkpoints TEXT CHECK (json_valid(checkpoints));

-- statement 3
ALTER TABLE turn_deliveries ADD COLUMN undone_at TEXT;

-- statement 4
ALTER TABLE thread_items ADD COLUMN undone_at TEXT;

-- statement 5
ALTER TABLE threads ADD COLUMN conversation_version INTEGER NOT NULL DEFAULT 1 CHECK (conversation_version >= 1);

-- statement 6
CREATE TABLE turn_undo_recoveries (
    command_id TEXT PRIMARY KEY NOT NULL,
    thread_id TEXT NOT NULL REFERENCES threads(id),
    plans TEXT NOT NULL CHECK (json_valid(plans)),
    state TEXT NOT NULL CHECK (state IN ('prepared', 'completed', 'recovered'))
  ) STRICT;

-- statement 7
CREATE INDEX turn_undo_recoveries_by_thread_state ON turn_undo_recoveries (thread_id, state);
