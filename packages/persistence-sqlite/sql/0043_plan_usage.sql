-- 0043_plan_usage: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE plan_usage_readings (
  account_id TEXT NOT NULL REFERENCES agent_accounts (id),
  agent_id TEXT NOT NULL,
  source TEXT NOT NULL,
  plan TEXT,
  windows TEXT NOT NULL CHECK (json_valid(windows)),
  observed_at TEXT NOT NULL CHECK (observed_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  PRIMARY KEY (account_id)
) STRICT;
