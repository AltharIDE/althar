-- 0102_canvas_boards: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE canvases_new (
    id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 4) = 'cnv_' AND length(id) = 36 AND substr(id, 5) NOT GLOB '*[^0-9a-f]*'),
    project_id TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 60 AND name NOT GLOB '*[^a-z0-9-]*'),
    title TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 120),
    kind TEXT NOT NULL CHECK (kind IN ('markdown', 'mermaid', 'svg', 'picture', 'html', 'boards')),
    group_name TEXT CHECK (group_name IS NULL OR (length(group_name) BETWEEN 1 AND 60 AND group_name NOT GLOB '*[^a-z0-9-]*')),
    created_by_actor_id TEXT NOT NULL REFERENCES actors (id),
    created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
    archived_at TEXT,
    archived_by_actor_id TEXT REFERENCES actors (id),
    UNIQUE (project_id, name),
    UNIQUE (id, project_id)
  ) STRICT;

-- statement 2
INSERT INTO canvases_new (id, project_id, name, title, kind, group_name, created_by_actor_id, created_at, archived_at, archived_by_actor_id)
    SELECT id, project_id, name, title, kind, group_name, created_by_actor_id, created_at, archived_at, archived_by_actor_id FROM canvases;

-- statement 3
DROP TABLE canvases;

-- statement 4
ALTER TABLE canvases_new RENAME TO canvases;

-- statement 5
CREATE INDEX canvases_by_project ON canvases (project_id, archived_at);

-- statement 6
CREATE TABLE canvas_versions_new (
    canvas_id TEXT NOT NULL REFERENCES canvases (id) ON DELETE CASCADE,
    number INTEGER NOT NULL CHECK (number >= 1),
    base INTEGER CHECK (base IS NULL OR (base >= 1 AND base < number)),
    manifest TEXT NOT NULL CHECK (length(manifest) = 64 AND manifest NOT GLOB '*[^0-9a-f]*'),
    entry TEXT NOT NULL,
    entry_sha256 TEXT NOT NULL CHECK (length(entry_sha256) = 64 AND entry_sha256 NOT GLOB '*[^0-9a-f]*'),
    kind TEXT NOT NULL CHECK (kind IN ('markdown', 'mermaid', 'svg', 'picture', 'html', 'boards')),
    title TEXT NOT NULL,
    note TEXT,
    files INTEGER NOT NULL CHECK (files >= 1),
    bytes INTEGER NOT NULL CHECK (bytes >= 0),
    actor_id TEXT NOT NULL REFERENCES actors (id),
    thread_id TEXT NOT NULL REFERENCES threads (id) ON DELETE CASCADE,
    task_id TEXT REFERENCES tasks (id) ON DELETE SET NULL,
    session_id TEXT,
    created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
    PRIMARY KEY (canvas_id, number)
  ) STRICT;

-- statement 7
INSERT INTO canvas_versions_new (canvas_id, number, base, manifest, entry, entry_sha256, kind, title, note, files, bytes, actor_id, thread_id, task_id, session_id, created_at)
    SELECT canvas_id, number, base, manifest, entry, entry_sha256, kind, title, note, files, bytes, actor_id, thread_id, task_id, session_id, created_at FROM canvas_versions;

-- statement 8
DROP TABLE canvas_versions;

-- statement 9
ALTER TABLE canvas_versions_new RENAME TO canvas_versions;
