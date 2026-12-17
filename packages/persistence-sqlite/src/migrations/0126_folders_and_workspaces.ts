/*
 * 0.13's names (docs/plans/shape.md, "What 0.13 holds"): a task's folder, which the store called a workspace, is a
 * folder; then the home is the workspace. Its tables, columns and indexes are renamed, and so is every word the store
 * keeps that the runtime reads back by name:
 *
 * - a folder's events, in the record and the change log: their aggregate type, `workspace`, is `folder`, and their
 *   types, `workspace.ready` and the rest, `folder.ready`;
 * - the vocabularies: the aggregate type's word, and a folder's states and kinds, whose tables are named after it;
 * - a preset's parts, whose `workspace` (copy, worktree or local) is its `folder`, and the parts a project was offered as
 *   a preset, kept as written (`project.preset_offered`'s signature, compared as a string), so they aren't offered again;
 * - a plan's and a run's parameters: where a task's move waits to go, `home` beside a worker's id, is `workspace`, and
 *   what the task says of it meanwhile names this workspace; whether it runs only there, `homeOnly`, is `workspaceOnly`.
 *
 * A home's id keeps its `home_` prefix: ids are stored, paired and signed (a relay pass names it), and a prefix is no
 * word anyone reads. SQLite renames what points at a table or a column with it (foreign keys, indexes, triggers); an
 * index is named again by dropping it and making it anew.
 */
export const statements: ReadonlyArray<string> = [
  // A task's folder.
  'ALTER TABLE vocab_workspace_state RENAME TO vocab_folder_state',
  'ALTER TABLE vocab_workspace_kind RENAME TO vocab_folder_kind',
  'ALTER TABLE workspaces RENAME TO folders',
  'ALTER TABLE workspace_snapshots RENAME TO folder_snapshots',
  'ALTER TABLE folder_snapshots RENAME COLUMN workspace_id TO folder_id',
  'ALTER TABLE helpers RENAME COLUMN workspace_id TO folder_id',
  'ALTER TABLE repository_changes RENAME COLUMN workspace_id TO folder_id',
  'DROP INDEX workspaces_by_task',
  'CREATE INDEX folders_by_task ON folders (task_id)',
  'DROP INDEX workspaces_one_per_branch',
  'CREATE UNIQUE INDEX folders_one_per_branch ON folders (task_id, binding_id, device_id, branch) WHERE reviewing IS NULL',
  'DROP INDEX workspaces_one_per_review',
  'CREATE UNIQUE INDEX folders_one_per_review ON folders (task_id, binding_id, device_id, reviewing) WHERE reviewing IS NOT NULL',
  'DROP INDEX workspace_snapshots_by_attempt',
  'CREATE INDEX folder_snapshots_by_attempt ON folder_snapshots (node_attempt_id)',
  'DROP INDEX workspace_snapshots_by_workspace',
  'CREATE INDEX folder_snapshots_by_folder ON folder_snapshots (folder_id, taken_at)',
  "INSERT INTO vocab_aggregate_type (word) VALUES ('folder')",
  "UPDATE record_events SET aggregate_type = 'folder' WHERE aggregate_type = 'workspace'",
  "UPDATE record_events SET type = 'folder.' || substr(type, length('workspace.') + 1) WHERE type GLOB 'workspace.*'",
  "UPDATE change_log SET aggregate_type = 'folder' WHERE aggregate_type = 'workspace'",
  "DELETE FROM vocab_aggregate_type WHERE word = 'workspace'",
  `UPDATE presets SET parts = json_remove(json_set(parts, '$.folder', json_extract(parts, '$.workspace')), '$.workspace')
    WHERE json_type(parts, '$.workspace') IS NOT NULL`,
  // Its key renamed where it stands, so the signature reads as the parts are written now, key for key.
  `UPDATE record_events SET payload = json_set(payload, '$.signature', replace(json_extract(payload, '$.signature'), '"workspace":', '"folder":'))
    WHERE aggregate_type = 'project' AND type = 'project.preset_offered' AND json_extract(payload, '$.signature') LIKE '%"workspace":%'`,
  // The home, which is the workspace.
  `UPDATE task_plans SET parameters = json_set(parameters, '$.movingTo.to', 'workspace')
    WHERE json_extract(parameters, '$.movingTo.to') = 'home'`,
  `UPDATE runs SET parameters = json_set(parameters, '$.movingTo.to', 'workspace')
    WHERE json_extract(parameters, '$.movingTo.to') = 'home'`,
  `UPDATE task_plans SET parameters = json_set(parameters, '$.movingTo.why', replace(json_extract(parameters, '$.movingTo.why'), 'this home', 'this workspace'))
    WHERE json_extract(parameters, '$.movingTo.why') LIKE '%this home%'`,
  `UPDATE runs SET parameters = json_set(parameters, '$.movingTo.why', replace(json_extract(parameters, '$.movingTo.why'), 'this home', 'this workspace'))
    WHERE json_extract(parameters, '$.movingTo.why') LIKE '%this home%'`,
  // A boolean read as JSON's, not as SQLite's 1 or 0.
  `UPDATE task_plans SET parameters = json_remove(json_set(parameters, '$.workspaceOnly', json(CASE json_type(parameters, '$.homeOnly') WHEN 'true' THEN 'true' ELSE 'false' END)), '$.homeOnly')
    WHERE json_type(parameters, '$.homeOnly') IN ('true', 'false')`,
  `UPDATE runs SET parameters = json_remove(json_set(parameters, '$.workspaceOnly', json(CASE json_type(parameters, '$.homeOnly') WHEN 'true' THEN 'true' ELSE 'false' END)), '$.homeOnly')
    WHERE json_type(parameters, '$.homeOnly') IN ('true', 'false')`,
  'ALTER TABLE runtime_homes RENAME TO runtime_workspaces',
  'ALTER TABLE api_commands RENAME COLUMN home_id TO workspace_id',
]
