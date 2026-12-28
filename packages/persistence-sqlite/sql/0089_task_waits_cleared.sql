-- 0089_task_waits_cleared: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE task_waits ADD COLUMN cleared_at TEXT;

-- statement 2
UPDATE task_waits SET cleared_at = created_at WHERE EXISTS (SELECT 1 FROM tasks b WHERE b.id = task_waits.on_task_id AND b.state = 'done');

-- statement 3
CREATE TRIGGER task_waits_cleared AFTER UPDATE OF state ON tasks WHEN NEW.state = 'done' BEGIN
    UPDATE task_waits SET cleared_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE on_task_id = NEW.id AND cleared_at IS NULL;
  END;
