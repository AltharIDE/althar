-- 0129_home_reads_by_index: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE tool_call_stops (
    item_id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects (id),
    kind TEXT NOT NULL,
    created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z')
  ) STRICT;

-- statement 2
CREATE INDEX tool_call_stops_by_project ON tool_call_stops (project_id, created_at);

-- statement 3
CREATE TRIGGER tool_call_stopped AFTER INSERT ON thread_items
    WHEN new.kind = 'tool_call' AND json_extract(new.content, '$.stopped') IS NOT NULL BEGIN
    INSERT INTO tool_call_stops (item_id, project_id, kind, created_at)
    VALUES (new.id, new.project_id, json_extract(new.content, '$.stopped'), new.created_at)
    ON CONFLICT (item_id) DO UPDATE SET kind = excluded.kind;
  END;

-- statement 4
CREATE TRIGGER tool_call_stopped_later AFTER UPDATE OF content ON thread_items
    WHEN new.kind = 'tool_call' AND json_extract(new.content, '$.stopped') IS NOT NULL BEGIN
    INSERT INTO tool_call_stops (item_id, project_id, kind, created_at)
    VALUES (new.id, new.project_id, json_extract(new.content, '$.stopped'), new.created_at)
    ON CONFLICT (item_id) DO UPDATE SET kind = excluded.kind;
  END;

-- statement 5
CREATE TRIGGER tool_call_stop_gone AFTER DELETE ON thread_items WHEN old.kind = 'tool_call' BEGIN
    DELETE FROM tool_call_stops WHERE item_id = old.id;
  END;

-- statement 6
CREATE INDEX observations_bots ON observations (project_id, observed_at) WHERE kind = 'bot_spoke';

-- statement 7
CREATE INDEX thread_items_pictures ON thread_items (thread_id, sequence) WHERE kind = 'pictures';

-- statement 8
CREATE INDEX record_events_no_report ON record_events (occurred_at) WHERE type = 'node_attempt.no_report';
