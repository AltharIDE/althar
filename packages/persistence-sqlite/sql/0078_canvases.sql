-- 0078_canvases: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
INSERT INTO vocab_thread_item_kind (word) VALUES ('canvas');

-- statement 2
INSERT INTO vocab_artifact_kind (word) VALUES ('canvas');

-- statement 3
INSERT INTO vocab_aggregate_type (word) VALUES ('canvas');

-- statement 4
CREATE TABLE canvases (
    id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 4) = 'cnv_' AND length(id) = 36 AND substr(id, 5) NOT GLOB '*[^0-9a-f]*'),
    project_id TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 60 AND name NOT GLOB '*[^a-z0-9-]*'),
    title TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 120),
    kind TEXT NOT NULL CHECK (kind IN ('markdown', 'mermaid', 'svg', 'picture', 'html')),
    group_name TEXT CHECK (group_name IS NULL OR (length(group_name) BETWEEN 1 AND 60 AND group_name NOT GLOB '*[^a-z0-9-]*')),
    created_by_actor_id TEXT NOT NULL REFERENCES actors (id),
    created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
    archived_at TEXT,
    archived_by_actor_id TEXT REFERENCES actors (id),
    UNIQUE (project_id, name),
    UNIQUE (id, project_id)
  ) STRICT;

-- statement 5
CREATE TABLE canvas_versions (
    canvas_id TEXT NOT NULL REFERENCES canvases (id) ON DELETE CASCADE,
    number INTEGER NOT NULL CHECK (number >= 1),
    base INTEGER CHECK (base IS NULL OR (base >= 1 AND base < number)),
    manifest TEXT NOT NULL CHECK (length(manifest) = 64 AND manifest NOT GLOB '*[^0-9a-f]*'),
    entry TEXT NOT NULL,
    entry_sha256 TEXT NOT NULL CHECK (length(entry_sha256) = 64 AND entry_sha256 NOT GLOB '*[^0-9a-f]*'),
    kind TEXT NOT NULL CHECK (kind IN ('markdown', 'mermaid', 'svg', 'picture', 'html')),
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

-- statement 6
CREATE TABLE canvas_copies (
    folder TEXT NOT NULL,
    path TEXT NOT NULL,
    canvas_id TEXT NOT NULL REFERENCES canvases (id) ON DELETE CASCADE,
    version INTEGER NOT NULL CHECK (version >= 1),
    manifest TEXT NOT NULL CHECK (length(manifest) = 64 AND manifest NOT GLOB '*[^0-9a-f]*'),
    thread_id TEXT NOT NULL REFERENCES threads (id) ON DELETE CASCADE,
    task_id TEXT REFERENCES tasks (id) ON DELETE SET NULL,
    updated_at TEXT NOT NULL CHECK (updated_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
    PRIMARY KEY (folder, path)
  ) STRICT;

-- statement 7
CREATE TABLE canvas_comments (
    id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 4) = 'ccm_' AND length(id) = 36 AND substr(id, 5) NOT GLOB '*[^0-9a-f]*'),
    canvas_id TEXT NOT NULL REFERENCES canvases (id) ON DELETE CASCADE,
    version INTEGER NOT NULL CHECK (version >= 1),
    anchor TEXT NOT NULL CHECK (json_valid(anchor)),
    body TEXT NOT NULL,
    author_actor_id TEXT NOT NULL REFERENCES actors (id),
    user_input_id TEXT NOT NULL REFERENCES user_inputs (id) ON DELETE CASCADE,
    thread_id TEXT NOT NULL REFERENCES threads (id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 1),
    created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
    UNIQUE (user_input_id, position)
  ) STRICT;

-- statement 8
CREATE TABLE canvas_resolutions (
    comment_id TEXT NOT NULL REFERENCES canvas_comments (id) ON DELETE CASCADE,
    sequence INTEGER NOT NULL CHECK (sequence >= 1),
    resolved INTEGER NOT NULL CHECK (resolved IN (0, 1)),
    by_version INTEGER CHECK (by_version IS NULL OR by_version >= 1),
    note TEXT,
    actor_id TEXT NOT NULL REFERENCES actors (id),
    session_id TEXT,
    created_at TEXT NOT NULL CHECK (created_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
    PRIMARY KEY (comment_id, sequence)
  ) STRICT;

-- statement 9
CREATE INDEX canvases_by_project ON canvases (project_id, archived_at);

-- statement 10
CREATE INDEX canvas_copies_by_canvas ON canvas_copies (canvas_id);

-- statement 11
CREATE INDEX canvas_comments_by_canvas ON canvas_comments (canvas_id, version);
