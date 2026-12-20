-- 0126_folders_and_workspaces: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE vocab_workspace_state RENAME TO vocab_folder_state;

-- statement 2
ALTER TABLE vocab_workspace_kind RENAME TO vocab_folder_kind;

-- statement 3
ALTER TABLE workspaces RENAME TO folders;

-- statement 4
ALTER TABLE workspace_snapshots RENAME TO folder_snapshots;

-- statement 5
ALTER TABLE folder_snapshots RENAME COLUMN workspace_id TO folder_id;

-- statement 6
ALTER TABLE helpers RENAME COLUMN workspace_id TO folder_id;

-- statement 7
ALTER TABLE repository_changes RENAME COLUMN workspace_id TO folder_id;

-- statement 8
DROP INDEX workspaces_by_task;

-- statement 9
CREATE INDEX folders_by_task ON folders (task_id);

-- statement 10
DROP INDEX workspaces_one_per_branch;

-- statement 11
CREATE UNIQUE INDEX folders_one_per_branch ON folders (task_id, binding_id, device_id, branch) WHERE reviewing IS NULL;

-- statement 12
DROP INDEX workspaces_one_per_review;

-- statement 13
CREATE UNIQUE INDEX folders_one_per_review ON folders (task_id, binding_id, device_id, reviewing) WHERE reviewing IS NOT NULL;

-- statement 14
DROP INDEX workspace_snapshots_by_attempt;

-- statement 15
CREATE INDEX folder_snapshots_by_attempt ON folder_snapshots (node_attempt_id);

-- statement 16
DROP INDEX workspace_snapshots_by_workspace;

-- statement 17
CREATE INDEX folder_snapshots_by_folder ON folder_snapshots (folder_id, taken_at);

-- statement 18
INSERT INTO vocab_aggregate_type (word) VALUES ('folder');

-- statement 19
UPDATE record_events SET aggregate_type = 'folder' WHERE aggregate_type = 'workspace';

-- statement 20
UPDATE record_events SET type = 'folder.' || substr(type, length('workspace.') + 1) WHERE type GLOB 'workspace.*';

-- statement 21
UPDATE change_log SET aggregate_type = 'folder' WHERE aggregate_type = 'workspace';

-- statement 22
DELETE FROM vocab_aggregate_type WHERE word = 'workspace';

-- statement 23
UPDATE presets SET parts = json_remove(json_set(parts, '$.folder', json_extract(parts, '$.workspace')), '$.workspace')
    WHERE json_type(parts, '$.workspace') IS NOT NULL;

-- statement 24
UPDATE record_events SET payload = json_set(payload, '$.signature', replace(json_extract(payload, '$.signature'), '"workspace":', '"folder":'))
    WHERE aggregate_type = 'project' AND type = 'project.preset_offered' AND json_extract(payload, '$.signature') LIKE '%"workspace":%';

-- statement 25
UPDATE task_plans SET parameters = json_set(parameters, '$.movingTo.to', 'workspace')
    WHERE json_extract(parameters, '$.movingTo.to') = 'home';

-- statement 26
UPDATE runs SET parameters = json_set(parameters, '$.movingTo.to', 'workspace')
    WHERE json_extract(parameters, '$.movingTo.to') = 'home';

-- statement 27
UPDATE task_plans SET parameters = json_set(parameters, '$.movingTo.why', replace(json_extract(parameters, '$.movingTo.why'), 'this home', 'this workspace'))
    WHERE json_extract(parameters, '$.movingTo.why') LIKE '%this home%';

-- statement 28
UPDATE runs SET parameters = json_set(parameters, '$.movingTo.why', replace(json_extract(parameters, '$.movingTo.why'), 'this home', 'this workspace'))
    WHERE json_extract(parameters, '$.movingTo.why') LIKE '%this home%';

-- statement 29
UPDATE task_plans SET parameters = json_remove(json_set(parameters, '$.workspaceOnly', json(CASE json_type(parameters, '$.homeOnly') WHEN 'true' THEN 'true' ELSE 'false' END)), '$.homeOnly')
    WHERE json_type(parameters, '$.homeOnly') IN ('true', 'false');

-- statement 30
UPDATE runs SET parameters = json_remove(json_set(parameters, '$.workspaceOnly', json(CASE json_type(parameters, '$.homeOnly') WHEN 'true' THEN 'true' ELSE 'false' END)), '$.homeOnly')
    WHERE json_type(parameters, '$.homeOnly') IN ('true', 'false');

-- statement 31
ALTER TABLE runtime_homes RENAME TO runtime_workspaces;

-- statement 32
ALTER TABLE api_commands RENAME COLUMN home_id TO workspace_id;
