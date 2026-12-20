-- 0120_instructions: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE TABLE instructions (
  scope TEXT NOT NULL CHECK (length(scope) > 0),
  scope_id TEXT NOT NULL,
  body TEXT NOT NULL,
  changed_by_actor_id TEXT NOT NULL REFERENCES actors (id),
  changed_at TEXT NOT NULL CHECK (changed_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
  PRIMARY KEY (scope, scope_id)
) STRICT;
