-- 0054_persons_word: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE mutation_receipts ADD COLUMN said_at TEXT;

-- statement 2
ALTER TABLE user_inputs ADD COLUMN sender_kind TEXT NOT NULL DEFAULT 'internal' CHECK (sender_kind IN ('window', 'paired_device', 'socket', 'internal'));

-- statement 3
ALTER TABLE user_inputs ADD COLUMN sender_device_id TEXT;

-- statement 4
ALTER TABLE user_inputs ADD COLUMN input_origin TEXT NOT NULL DEFAULT 'system' CHECK (input_origin IN ('news', 'system'));

-- statement 5
ALTER TABLE turn_deliveries ADD COLUMN origin TEXT NOT NULL DEFAULT 'system' CHECK (origin IN ('person', 'news', 'system'));

-- statement 6
INSERT INTO vocab_aggregate_type (word) VALUES ('errand');

-- statement 7
CREATE TABLE errands (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id),
    thread_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    words TEXT NOT NULL,
    resume_message_id TEXT,
    resume_words TEXT,
    paused_after_sequence INTEGER,
    state TEXT NOT NULL CHECK (state IN ('open', 'paused', 'done', 'cancelled')),
    reason TEXT,
    created_at TEXT NOT NULL,
    news_at TEXT NOT NULL,
    reminded_at TEXT,
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
    FOREIGN KEY (thread_id, project_id) REFERENCES threads(id, project_id),
    FOREIGN KEY (message_id, project_id) REFERENCES user_inputs(id, project_id),
    FOREIGN KEY (resume_message_id, project_id) REFERENCES user_inputs(id, project_id),
    UNIQUE(id, project_id)
  ) STRICT;

-- statement 8
CREATE TABLE errand_steps (
    errand_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    step_key TEXT NOT NULL,
    position INTEGER NOT NULL CHECK (position >= 1),
    tool TEXT NOT NULL,
    task_id TEXT,
    target TEXT NOT NULL,
    head TEXT,
    target_branch TEXT,
    request TEXT NOT NULL CHECK (json_valid(request)),
    waits TEXT NOT NULL CHECK (json_valid(waits)),
    state TEXT NOT NULL CHECK (state IN ('waiting', 'done')),
    FOREIGN KEY (errand_id, project_id) REFERENCES errands(id, project_id),
    FOREIGN KEY (task_id, project_id) REFERENCES tasks(id, project_id),
    PRIMARY KEY (errand_id, step_key),
    UNIQUE (errand_id, position)
  ) STRICT;

-- statement 9
CREATE INDEX errands_open ON errands(project_id, state);

-- statement 10
CREATE INDEX errand_steps_task ON errand_steps(task_id);
