-- 0107_pressed_errands: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE errands_new (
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
    FOREIGN KEY (resume_message_id, project_id) REFERENCES user_inputs(id, project_id),
    UNIQUE(id, project_id)
  ) STRICT;

-- statement 2
INSERT INTO errands_new (id, project_id, thread_id, message_id, words, resume_message_id, resume_words, paused_after_sequence,
      state, reason, created_at, news_at, reminded_at, revision)
    SELECT id, project_id, thread_id, message_id, words, resume_message_id, resume_words, paused_after_sequence,
      state, reason, created_at, news_at, reminded_at, revision FROM errands;

-- statement 3
DROP TABLE errands;

-- statement 4
ALTER TABLE errands_new RENAME TO errands;

-- statement 5
CREATE INDEX errands_open ON errands(project_id, state);
