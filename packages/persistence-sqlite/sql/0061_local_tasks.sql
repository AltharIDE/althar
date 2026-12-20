-- 0061_local_tasks: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE vocab_works_in (word TEXT PRIMARY KEY NOT NULL) STRICT;

-- statement 2
INSERT INTO vocab_works_in (word) VALUES ('worktree'), ('checkout');

-- statement 3
ALTER TABLE workspaces ADD COLUMN kind TEXT REFERENCES vocab_works_in (word);

-- statement 4
ALTER TABLE workspaces ADD COLUMN returns_to TEXT;

-- statement 5
ALTER TABLE workspaces ADD COLUMN returned_at TEXT CHECK (returned_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z');

-- statement 6
INSERT INTO vocab_hold_reason (word) VALUES ('checkout');

-- statement 7
INSERT INTO vocab_attention_kind (word) VALUES ('checkout');
