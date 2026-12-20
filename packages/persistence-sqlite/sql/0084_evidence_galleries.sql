-- 0084_evidence_galleries: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE evidence_galleries (
    thread_id TEXT PRIMARY KEY REFERENCES threads (id) ON DELETE CASCADE,
    scope TEXT NOT NULL,
    through_sequence INTEGER NOT NULL CHECK (through_sequence >= 0),
    handoff INTEGER NOT NULL CHECK (handoff >= 0),
    shots TEXT NOT NULL CHECK (json_valid(shots))
  ) STRICT;

-- statement 2
CREATE INDEX thread_items_gallery_reports ON thread_items (thread_id, sequence) WHERE kind = 'step_result';
