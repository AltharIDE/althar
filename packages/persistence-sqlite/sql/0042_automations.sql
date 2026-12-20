-- 0042_automations: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE vocab_automation_state (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 2
INSERT INTO vocab_automation_state (word) VALUES ('proposed'), ('on'), ('paused'), ('deleted');

-- statement 3
CREATE TABLE vocab_automation_paused_by (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 4
INSERT INTO vocab_automation_paused_by (word) VALUES ('person'), ('itself');

-- statement 5
CREATE TABLE vocab_automation_occurrence_cause (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 6
INSERT INTO vocab_automation_occurrence_cause (word) VALUES ('schedule'), ('now');

-- statement 7
CREATE TABLE vocab_automation_occurrence_state (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 8
INSERT INTO vocab_automation_occurrence_state (word) VALUES ('starting'), ('running'), ('made'), ('nothing'), ('failed'), ('missed'), ('skipped');

-- statement 9
INSERT INTO vocab_aggregate_type (word) VALUES ('automation'), ('automation_occurrence');

-- statement 10
INSERT INTO vocab_thread_item_kind (word) VALUES ('automation');

-- statement 11
CREATE TABLE automations (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 5) = 'auto_' AND length(id) = 37 AND substr(id, 6) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  device_id TEXT NOT NULL REFERENCES devices (id),
  state TEXT NOT NULL REFERENCES vocab_automation_state (word),
  paused_by TEXT REFERENCES vocab_automation_paused_by (word),
  pause_reason TEXT,
  definition INTEGER NOT NULL CHECK (definition >= 1),
  posts_reviews INTEGER NOT NULL DEFAULT 0 CHECK (posts_reviews IN (0, 1)),
  since TEXT CHECK (since GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  made_by_actor_id TEXT NOT NULL REFERENCES actors (id),
  created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  updated_at TEXT NOT NULL CHECK (updated_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  UNIQUE (id, project_id),
  CHECK ((state = 'paused') = (paused_by IS NOT NULL)),
  CHECK (state = 'paused' OR pause_reason IS NULL),
  CHECK (state <> 'on' OR since IS NOT NULL)
) STRICT;

-- statement 12
CREATE INDEX automations_by_project ON automations (project_id);

-- statement 13
CREATE TABLE automation_definitions (
  automation_id TEXT NOT NULL,
  project_id TEXT NOT NULL REFERENCES projects (id),
  number INTEGER NOT NULL CHECK (number >= 1),
  name TEXT NOT NULL,
  prompt TEXT NOT NULL,
  parts TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(parts)),
  made_by_actor_id TEXT NOT NULL REFERENCES actors (id),
  made_at TEXT NOT NULL CHECK (made_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  PRIMARY KEY (automation_id, number),
  FOREIGN KEY (automation_id, project_id) REFERENCES automations (id, project_id)
) STRICT;

-- statement 14
CREATE TABLE automation_occurrences (
  id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 4) = 'occ_' AND length(id) = 36 AND substr(id, 5) NOT GLOB '*[^0-9a-f]*'),
  project_id TEXT NOT NULL REFERENCES projects (id),
  automation_id TEXT NOT NULL,
  definition INTEGER NOT NULL,
  cause TEXT NOT NULL REFERENCES vocab_automation_occurrence_cause (word),
  slot TEXT NOT NULL,
  subject TEXT NOT NULL DEFAULT '',
  subject_title TEXT,
  state TEXT NOT NULL REFERENCES vocab_automation_occurrence_state (word),
  reason TEXT,
  task_id TEXT,
  due_at TEXT NOT NULL CHECK (due_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  fired_at TEXT NOT NULL CHECK (fired_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  ended_at TEXT CHECK (ended_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  UNIQUE (id, project_id),
  FOREIGN KEY (automation_id, project_id) REFERENCES automations (id, project_id),
  FOREIGN KEY (task_id, project_id) REFERENCES tasks (id, project_id),
  FOREIGN KEY (automation_id, definition) REFERENCES automation_definitions (automation_id, number),
  UNIQUE (automation_id, slot, subject),
  CHECK (state <> 'running' OR task_id IS NOT NULL),
  CHECK ((state IN ('made', 'nothing', 'failed', 'missed', 'skipped')) = (ended_at IS NOT NULL))
) STRICT;

-- statement 15
CREATE INDEX automation_occurrences_by_automation ON automation_occurrences (automation_id, fired_at);

-- statement 16
CREATE INDEX automation_occurrences_by_task ON automation_occurrences (task_id) WHERE task_id IS NOT NULL;

-- statement 17
CREATE INDEX automation_occurrences_by_project ON automation_occurrences (project_id);
