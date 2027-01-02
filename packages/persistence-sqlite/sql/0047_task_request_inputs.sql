-- 0047_task_request_inputs: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE task_request_inputs (
  project_id TEXT NOT NULL REFERENCES projects (id),
  task_id TEXT NOT NULL,
  position INTEGER NOT NULL CHECK (position >= 1),
  user_input_id TEXT NOT NULL,
  PRIMARY KEY (task_id, position),
  FOREIGN KEY (task_id, project_id) REFERENCES tasks (id, project_id),
  FOREIGN KEY (user_input_id, project_id) REFERENCES user_inputs (id, project_id)
) STRICT;
