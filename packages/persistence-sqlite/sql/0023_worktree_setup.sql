-- 0023_worktree_setup: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE workspaces ADD COLUMN setup TEXT CHECK (json_valid(setup));

-- statement 2
INSERT INTO vocab_thread_item_kind (word) VALUES ('setup');

-- statement 3
UPDATE workspaces SET setup = json_object('at', created_at, 'command', NULL, 'code', NULL, 'timedOut', json('false'), 'last', NULL)
    WHERE state = 'ready' AND task_id IN (
      SELECT t.task_id FROM threads t JOIN provider_sessions s ON s.thread_id = t.id WHERE t.kind = 'task');
