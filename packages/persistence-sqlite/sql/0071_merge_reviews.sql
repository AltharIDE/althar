-- 0071_merge_reviews: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE merge_reviews (
    url TEXT PRIMARY KEY NOT NULL,
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    number INTEGER,
    base TEXT CHECK (base IS NULL OR (length(base) IN (40, 64) AND base NOT GLOB '*[^0-9a-f]*')),
    head TEXT,
    state TEXT NOT NULL CHECK (state IN ('owed', 'running', 'clear', 'found', 'fixing', 'left', 'stopped')),
    reviewer TEXT CHECK (json_valid(reviewer)),
    verdict TEXT CHECK (verdict IN ('pass', 'changes_requested')),
    summary TEXT,
    findings TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(findings)),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    message TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
  ) STRICT;

-- statement 2
CREATE INDEX merge_reviews_by_task ON merge_reviews (task_id);

-- statement 3
INSERT INTO merge_reviews (url, task_id, project_id, state, attempts, message, created_at, updated_at)
    SELECT x.url, r.task_id, r.project_id, 'owed', r.attempts, r.message, r.created_at, r.updated_at
    FROM reviews_after_merge r
    JOIN external_links x ON x.id = (
      SELECT l.id FROM external_links l WHERE l.task_id = r.task_id AND l.kind = 'change'
        AND json_extract(l.snapshot, '$.state') = 'merged'
      ORDER BY l.created_at DESC, l.rowid DESC LIMIT 1)
    WHERE NOT EXISTS (SELECT 1 FROM external_links rv WHERE rv.kind = 'review' AND rv.url = x.url);
