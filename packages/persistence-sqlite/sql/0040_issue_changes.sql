-- 0040_issue_changes: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE vocab_issue_change_state (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 2
INSERT INTO vocab_issue_change_state (word) VALUES ('pending'), ('applying'), ('applied'), ('failed'), ('discarded');

-- statement 3
INSERT INTO vocab_thread_item_kind (word) VALUES ('issue_changes');

-- statement 4
INSERT INTO vocab_aggregate_type (word) VALUES ('issue_change');

-- statement 5
CREATE TABLE issue_changes (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 4) = 'ich_' AND length(id) = 36 AND substr(id, 5) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  thread_id TEXT NOT NULL,
  changes TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(changes)),
  note TEXT,
  state TEXT NOT NULL REFERENCES vocab_issue_change_state (word),
  error TEXT,
  direct INTEGER NOT NULL DEFAULT 0 CHECK (direct IN (0, 1)),
  proposed_by TEXT NOT NULL CHECK (proposed_by IN ('coordinator', 'lead', 'althar')),
  proposed_by_actor_id TEXT NOT NULL REFERENCES actors (id),
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  updated_at TEXT NOT NULL CHECK (updated_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  decided_at TEXT CHECK (decided_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  FOREIGN KEY (thread_id, project_id) REFERENCES threads (id, project_id),
  UNIQUE (id, project_id),
  CHECK ((state = 'failed') = (error IS NOT NULL))
) STRICT;

-- statement 6
CREATE INDEX issue_changes_by_project ON issue_changes (project_id);

-- statement 7
CREATE INDEX issue_changes_by_thread ON issue_changes (thread_id, state);

-- statement 8
ALTER TABLE issue_drafts ADD COLUMN priority TEXT CHECK (priority IN ('urgent', 'high', 'medium', 'low', 'none'));

-- statement 9
UPDATE thread_items SET content = json_set(content, '$.priority', json('null')) WHERE kind = 'issue_draft' AND json_type(content, '$.priority') IS NULL;
