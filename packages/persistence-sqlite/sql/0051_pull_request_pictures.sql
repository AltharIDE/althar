-- 0051_pull_request_pictures: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE pull_request_pictures (
  link_id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL REFERENCES projects (id),
  comment_id TEXT,
  comment_url TEXT,
  shown TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(shown)),
  earlier TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(earlier)),
  left_out TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(left_out)),
  uploads TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(uploads)),
  posted_at TEXT CHECK (posted_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  failed TEXT,
  updated_at TEXT NOT NULL CHECK (updated_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  FOREIGN KEY (link_id, project_id) REFERENCES external_links (id, project_id)
) STRICT;
