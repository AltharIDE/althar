-- 0045_input_files: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE user_input_files (
  project_id TEXT NOT NULL REFERENCES projects (id),
  user_input_id TEXT NOT NULL,
  position INTEGER NOT NULL CHECK (position >= 1),
  name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 255),
  kind TEXT NOT NULL CHECK (kind IN ('file', 'folder')),
  media_type TEXT,
  bytes INTEGER NOT NULL CHECK (bytes >= 0),
  entries INTEGER CHECK ((entries IS NULL) = (kind = 'file') AND (entries IS NULL OR entries >= 0)),
  path TEXT NOT NULL CHECK (length(path) >= 1),
  PRIMARY KEY (user_input_id, position),
  FOREIGN KEY (user_input_id, project_id) REFERENCES user_inputs (id, project_id)
) STRICT;
