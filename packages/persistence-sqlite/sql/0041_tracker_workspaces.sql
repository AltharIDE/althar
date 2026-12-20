-- 0041_tracker_workspaces: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE connections ADD COLUMN workspace_key TEXT;

-- statement 2
ALTER TABLE connections ADD COLUMN workspace_name TEXT;

-- statement 3
DROP INDEX one_connection_per_account;

-- statement 4
CREATE UNIQUE INDEX one_connection_per_account ON connections (device_id, product, web_url, account_id, coalesce(workspace_key, '')) WHERE state <> 'removed';

-- statement 5
ALTER TABLE projects ADD COLUMN tracker_connection_id TEXT REFERENCES connections (id);

-- statement 6
ALTER TABLE projects ADD COLUMN tracker_container_id TEXT CHECK (tracker_container_id IS NULL OR tracker_connection_id IS NOT NULL);

-- statement 7
ALTER TABLE projects ADD COLUMN tracker_container_name TEXT CHECK ((tracker_container_name IS NULL) = (tracker_container_id IS NULL));
