-- 0065_setting_changes: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
INSERT INTO vocab_aggregate_type (word) VALUES ('setting');

-- statement 2
INSERT INTO vocab_thread_item_kind (word) VALUES ('setting');

-- statement 3
CREATE TABLE setting_changes (
    id TEXT PRIMARY KEY NOT NULL,
    -- Null for Althar's own settings.
    project_id TEXT REFERENCES projects(id),
    section TEXT NOT NULL,
    -- What the change sets, in the shape change_settings takes it, and each setting's value before and after.
    change TEXT NOT NULL,
    before TEXT NOT NULL,
    after TEXT NOT NULL,
    by_kind TEXT NOT NULL CHECK (by_kind IN ('coordinator', 'lead')),
    by_task_id TEXT REFERENCES tasks(id),
    thread_id TEXT NOT NULL REFERENCES threads(id),
    item_id TEXT,
    words TEXT,
    loosens INTEGER NOT NULL DEFAULT 0 CHECK (loosens IN (0, 1)),
    state TEXT NOT NULL CHECK (state IN ('asked', 'done', 'undone', 'declined', 'moot')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1)
  ) STRICT;

-- statement 4
CREATE INDEX setting_changes_by_project ON setting_changes(project_id, state, created_at);
