-- 0021_input_images: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE user_input_images (
  project_id TEXT NOT NULL REFERENCES projects (id),
  user_input_id TEXT NOT NULL,
  position INTEGER NOT NULL CHECK (position >= 1),
  artifact_id TEXT NOT NULL,
  PRIMARY KEY (user_input_id, position),
  FOREIGN KEY (user_input_id, project_id) REFERENCES user_inputs (id, project_id),
  FOREIGN KEY (artifact_id, project_id) REFERENCES artifacts (id, project_id)
) STRICT;
