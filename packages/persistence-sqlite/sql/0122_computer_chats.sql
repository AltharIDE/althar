-- 0122_computer_chats: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE projects ADD COLUMN kind TEXT NOT NULL DEFAULT 'repository' CHECK (kind IN ('repository', 'computer'));

-- statement 2
ALTER TABLE projects ADD COLUMN device_id TEXT REFERENCES devices (id) CHECK ((device_id IS NOT NULL) = (kind = 'computer'));

-- statement 3
CREATE UNIQUE INDEX projects_computer ON projects (device_id) WHERE kind = 'computer';

-- statement 4
DROP VIEW finder_conversation_source;

-- statement 5
CREATE VIEW finder_conversation_source AS SELECT t.id AS source_id, t.project_id, t.id AS thread_id, NULL AS task_id, NULL AS item_id,
      p.name || '’s conversation' AS title, '' AS body, '' AS ref, NULL AS url, t.created_at AS changed_at, '' AS state
    FROM threads t JOIN projects p ON p.id = t.project_id WHERE t.kind = 'coordinator' AND p.kind = 'repository';

-- statement 6
CREATE TABLE pins (
  actor_id TEXT NOT NULL REFERENCES actors (id),
  task_id TEXT NOT NULL,
  project_id TEXT NOT NULL REFERENCES projects (id),
  pinned_at TEXT NOT NULL CHECK (pinned_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  PRIMARY KEY (actor_id, task_id),
  FOREIGN KEY (task_id, project_id) REFERENCES tasks (id, project_id) ON DELETE CASCADE
) STRICT;

-- statement 7
CREATE INDEX pins_latest ON pins (actor_id, project_id, pinned_at);
