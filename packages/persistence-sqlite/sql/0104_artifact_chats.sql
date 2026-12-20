-- 0104_artifact_chats: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE tasks ADD COLUMN artifact_chat INTEGER NOT NULL DEFAULT 0 CHECK (artifact_chat IN (0, 1));

-- statement 2
ALTER TABLE tasks ADD COLUMN artifact_canvas_id TEXT REFERENCES canvases (id) ON DELETE SET NULL;

-- statement 3
CREATE INDEX tasks_by_artifact ON tasks (artifact_canvas_id) WHERE artifact_canvas_id IS NOT NULL;
