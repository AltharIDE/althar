-- 0108_canvas_seen: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE canvas_seen (
    canvas_id TEXT PRIMARY KEY NOT NULL REFERENCES canvases(id) ON DELETE CASCADE,
    version INTEGER NOT NULL CHECK (version >= 1),
    seen_at TEXT NOT NULL
  ) STRICT;

-- statement 2
INSERT INTO canvas_seen (canvas_id, version, seen_at)
    SELECT canvas_id, max(number), max(created_at) FROM canvas_versions GROUP BY canvas_id;
