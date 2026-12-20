-- 0123_logs: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE change_log_places (
    -- The change, by its cursor in change_log.
    cursor INTEGER PRIMARY KEY,
    -- The log: a project's id, or '' for the home's own.
    log TEXT NOT NULL CHECK (log = '' OR (substr(log, 1, 5) = 'proj_' AND length(log) = 37 AND substr(log, 6) NOT GLOB '*[^0-9a-f]*')),
    -- Its place there: 1 for the log's first change, and one more for each after it.
    sequence INTEGER NOT NULL CHECK (sequence >= 1)
  ) STRICT;

-- statement 2
INSERT INTO change_log_places (cursor, log, sequence)
    SELECT cursor, coalesce(project_id, ''), row_number() OVER (PARTITION BY project_id ORDER BY cursor) FROM change_log ORDER BY cursor;

-- statement 3
CREATE UNIQUE INDEX change_log_places_in_log ON change_log_places (log, sequence);

-- statement 4
CREATE TRIGGER change_log_place AFTER INSERT ON change_log BEGIN
    INSERT INTO change_log_places (cursor, log, sequence)
      SELECT NEW.cursor, coalesce(NEW.project_id, ''), coalesce(max(sequence), 0) + 1 FROM change_log_places WHERE log = coalesce(NEW.project_id, '');
  END;
