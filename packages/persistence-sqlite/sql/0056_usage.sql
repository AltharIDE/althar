-- 0056_usage: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE provider_sessions ADD COLUMN reported_cost REAL CHECK (reported_cost IS NULL OR reported_cost >= 0);

-- statement 2
ALTER TABLE provider_sessions ADD COLUMN reported_currency TEXT;

-- statement 3
CREATE TABLE plan_usage_weeks (
  account_id TEXT NOT NULL REFERENCES agent_accounts (id),
  used_percent REAL NOT NULL CHECK (used_percent >= 0 AND used_percent <= 100),
  resets_at TEXT,
  observed_at TEXT NOT NULL CHECK (observed_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  PRIMARY KEY (account_id, observed_at)
) STRICT;

-- statement 4
CREATE INDEX agent_accounts_of_agent ON agent_accounts (device_id, agent_id) WHERE removed_at IS NULL;
