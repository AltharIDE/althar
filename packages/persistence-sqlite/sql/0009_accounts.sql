-- 0009_accounts: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
INSERT INTO vocab_aggregate_type (word) VALUES ('agent_account');

-- statement 2
CREATE TABLE agent_accounts (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 4) = 'acc_' AND length(id) = 36 AND substr(id, 5) NOT GLOB '*[^0-9a-f]*'),
  agent_id TEXT NOT NULL,
  device_id TEXT NOT NULL REFERENCES devices (id),
  name TEXT NOT NULL CHECK (length(trim(name)) > 0),
  home TEXT,
  position INTEGER NOT NULL CHECK (position >= 0),
  adopted_from TEXT,
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  removed_at TEXT CHECK (removed_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1)
) STRICT;

-- statement 3
CREATE UNIQUE INDEX agent_accounts_usual ON agent_accounts (device_id, agent_id) WHERE home IS NULL AND removed_at IS NULL;

-- statement 4
CREATE UNIQUE INDEX agent_accounts_by_home ON agent_accounts (device_id, home) WHERE home IS NOT NULL AND removed_at IS NULL;

-- statement 5
ALTER TABLE principals ADD COLUMN account_id TEXT REFERENCES agent_accounts (id);

-- statement 6
ALTER TABLE provider_sessions ADD COLUMN account_id TEXT REFERENCES agent_accounts (id);
