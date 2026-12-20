-- 0020_issue_drafts: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE vocab_issue_draft_state (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 2
INSERT INTO vocab_issue_draft_state (word) VALUES ('pending'), ('filing'), ('filed'), ('failed'), ('uncertain'), ('discarded');

-- statement 3
INSERT INTO vocab_thread_item_kind (word) VALUES ('issue_draft');

-- statement 4
INSERT INTO vocab_aggregate_type (word) VALUES ('issue_draft');

-- statement 5
CREATE TABLE issue_drafts (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 4) = 'idr_' AND length(id) = 36 AND substr(id, 5) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  thread_id TEXT NOT NULL,
  connection_id TEXT NOT NULL REFERENCES connections (id),
  product TEXT NOT NULL REFERENCES vocab_connection_product (word),
  tracker_name TEXT NOT NULL,
  container TEXT NOT NULL,
  container_name TEXT NOT NULL,
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  labels TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(labels)),
  state TEXT NOT NULL REFERENCES vocab_issue_draft_state (word),
  error TEXT,
  issue_ref TEXT,
  issue_key TEXT,
  issue_url TEXT,
  drafted_by_actor_id TEXT NOT NULL REFERENCES actors (id),
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  updated_at TEXT NOT NULL CHECK (updated_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  decided_at TEXT CHECK (decided_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  FOREIGN KEY (thread_id, project_id) REFERENCES threads (id, project_id),
  UNIQUE (id, project_id),
  CHECK ((state = 'filed') = (issue_url IS NOT NULL AND issue_ref IS NOT NULL AND issue_key IS NOT NULL)),
  CHECK ((state IN ('failed', 'uncertain')) = (error IS NOT NULL))
) STRICT;

-- statement 6
CREATE INDEX issue_drafts_by_project ON issue_drafts (project_id);
