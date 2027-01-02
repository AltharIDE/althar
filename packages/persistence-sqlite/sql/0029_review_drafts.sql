-- 0029_review_drafts: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE vocab_review_draft_state (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 2
INSERT INTO vocab_review_draft_state (word) VALUES ('pending'), ('posting'), ('posted'), ('failed'), ('uncertain'), ('discarded');

-- statement 3
CREATE TABLE vocab_review_verdict (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 4
INSERT INTO vocab_review_verdict (word) VALUES ('approve'), ('changes'), ('comment');

-- statement 5
INSERT INTO vocab_thread_item_kind (word) VALUES ('review_draft');

-- statement 6
INSERT INTO vocab_aggregate_type (word) VALUES ('review_draft');

-- statement 7
INSERT INTO vocab_external_kind (word) VALUES ('review');

-- statement 8
CREATE TABLE review_drafts (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 4) = 'rdr_' AND length(id) = 36 AND substr(id, 5) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  task_id TEXT NOT NULL,
  thread_id TEXT NOT NULL,
  connection_id TEXT NOT NULL REFERENCES connections (id),
  product TEXT NOT NULL REFERENCES vocab_connection_product (word),
  repository TEXT NOT NULL,
  number INTEGER NOT NULL CHECK (number >= 1),
  url TEXT NOT NULL,
  title TEXT NOT NULL,
  author TEXT NOT NULL,
  outside INTEGER NOT NULL CHECK (outside IN (0, 1)),
  head_commit TEXT NOT NULL CHECK (length(head_commit) IN (40, 64) AND head_commit NOT GLOB '*[^0-9a-f]*'),
  drafter TEXT,
  account TEXT,
  suggested TEXT NOT NULL REFERENCES vocab_review_verdict (word),
  verdict TEXT REFERENCES vocab_review_verdict (word),
  summary TEXT NOT NULL,
  comments TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(comments)),
  state TEXT NOT NULL REFERENCES vocab_review_draft_state (word),
  error TEXT,
  review_ref TEXT,
  review_url TEXT,
  drafted_by_actor_id TEXT NOT NULL REFERENCES actors (id),
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  updated_at TEXT NOT NULL CHECK (updated_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  decided_at TEXT CHECK (decided_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  FOREIGN KEY (task_id, project_id) REFERENCES tasks (id, project_id),
  FOREIGN KEY (thread_id, project_id) REFERENCES threads (id, project_id),
  UNIQUE (id, project_id),
  CHECK ((state = 'posted') = (review_ref IS NOT NULL AND decided_at IS NOT NULL)),
  CHECK ((state IN ('failed', 'uncertain')) = (error IS NOT NULL)),
  CHECK (state <> 'posted' OR verdict IS NOT NULL)
) STRICT;

-- statement 9
CREATE INDEX review_drafts_by_task ON review_drafts (task_id);

-- statement 10
CREATE INDEX review_drafts_by_project ON review_drafts (project_id);
