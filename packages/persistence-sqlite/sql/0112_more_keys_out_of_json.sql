-- 0112_more_keys_out_of_json: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE change_log_of (
    cursor INTEGER PRIMARY KEY REFERENCES change_log (cursor),
    -- The task it may move the card of, and the thread a window reads again for it: none where it is of none.
    task_id TEXT,
    thread_id TEXT
  ) STRICT;

-- statement 2
CREATE TABLE change_log_history (
    -- Changes before this one have no row of what they are of yet.
    unfilled_before INTEGER NOT NULL
  ) STRICT;

-- statement 3
INSERT INTO change_log_history (unfilled_before) SELECT latest + 1 FROM (SELECT max(cursor) AS latest FROM change_log) WHERE latest IS NOT NULL;

-- statement 4
ALTER TABLE external_links ADD COLUMN state TEXT;

-- statement 5
DROP TRIGGER finder_link_update;

-- statement 6
UPDATE external_links SET state = json_extract(snapshot, '$.state') WHERE json_type(snapshot, '$.state') = 'text';

-- statement 7
CREATE TRIGGER finder_link_update AFTER UPDATE ON external_links BEGIN
        INSERT INTO finder_dirty(source, source_id) VALUES ('link', new.id) ON CONFLICT(source, source_id) DO NOTHING;
      END;

-- statement 8
CREATE INDEX external_links_by_state ON external_links (state) WHERE state IS NOT NULL;

-- statement 9
ALTER TABLE thread_items ADD COLUMN step TEXT;

-- statement 10
DROP TRIGGER finder_said_update;

-- statement 11
UPDATE thread_items SET step = json_extract(content, '$.step') WHERE kind = 'step_result' AND json_type(content, '$.step') = 'text';

-- statement 12
CREATE TRIGGER finder_said_update AFTER UPDATE ON thread_items WHEN new.kind IN ('user_message', 'agent_message', 'step_result', 'arrival') OR old.kind IN ('user_message', 'agent_message', 'step_result', 'arrival') BEGIN
        INSERT INTO finder_dirty(source, source_id) VALUES ('said', new.id) ON CONFLICT(source, source_id) DO NOTHING;
      END;

-- statement 13
CREATE INDEX thread_items_steps ON thread_items (thread_id, step) WHERE kind = 'step_result';
