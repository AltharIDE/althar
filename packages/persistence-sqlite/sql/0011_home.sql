-- 0011_home: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE projects ADD COLUMN ink TEXT NOT NULL DEFAULT 'clay' CHECK (ink IN ('clay', 'ochre', 'olive', 'moss', 'teal', 'slate', 'rose', 'umber'));

-- statement 2
UPDATE projects SET ink = (
    SELECT json_extract('["clay","ochre","olive","moss","teal","slate","rose","umber"]', '$[' || ((made.n - 1) % 8) || ']')
    FROM (SELECT id, row_number() OVER (ORDER BY created_at, rowid) AS n FROM projects) made WHERE made.id = projects.id);

-- statement 3
ALTER TABLE devices ADD COLUMN home_looked_at TEXT CHECK (home_looked_at GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z');
