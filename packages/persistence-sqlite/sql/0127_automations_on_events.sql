-- 0127_automations_on_events: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE automation_seen (
  automation_id TEXT NOT NULL,
  project_id TEXT NOT NULL REFERENCES projects (id),
  subject TEXT NOT NULL DEFAULT '',
  since TEXT NOT NULL CHECK (since GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  listed_at TEXT NOT NULL CHECK (listed_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  PRIMARY KEY (automation_id, subject),
  FOREIGN KEY (automation_id, project_id) REFERENCES automations (id, project_id)
) STRICT;

-- statement 2
CREATE INDEX automation_seen_by_project ON automation_seen (project_id);

-- statement 3
ALTER TABLE automation_occurrences ADD COLUMN head TEXT;
