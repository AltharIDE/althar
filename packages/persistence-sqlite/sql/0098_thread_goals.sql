-- 0098_thread_goals: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE thread_goals (
    thread_id TEXT PRIMARY KEY NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
    generation INTEGER NOT NULL CHECK (generation > 0),
    objective TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('active', 'paused', 'blocked', 'complete', 'limited', 'cleared')),
    rounds INTEGER NOT NULL CHECK (rounds >= 0),
    round_limit INTEGER NOT NULL CHECK (round_limit > 0),
    launch_agent TEXT,
    launch_model TEXT,
    launch_effort TEXT,
    progress TEXT,
    detail TEXT
  ) STRICT;

-- statement 2
CREATE INDEX active_thread_goals ON thread_goals (thread_id) WHERE status = 'active';

-- statement 3
ALTER TABLE turn_deliveries ADD COLUMN goal_revision INTEGER;

-- statement 4
ALTER TABLE turn_deliveries ADD COLUMN goal_round INTEGER NOT NULL DEFAULT 0 CHECK (goal_round IN (0, 1));
