-- 0067_fast_lane: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
INSERT INTO vocab_thread_item_kind (word) VALUES ('small_change');

-- statement 2
INSERT INTO vocab_thread_item_kind (word) VALUES ('model_move');

-- statement 3
CREATE TABLE task_model_keeps (
    task_id TEXT PRIMARY KEY NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    -- The agent the person kept the task's lead on, and the model it kept.
    agent_id TEXT NOT NULL,
    model TEXT NOT NULL,
    kept_at TEXT NOT NULL
  ) STRICT;
