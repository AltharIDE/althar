-- 0101_bounded_home_search: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE INDEX tasks_settled_by_project ON tasks (project_id, settled_at DESC, id DESC) WHERE state IN ('done', 'abandoned');

-- statement 2
CREATE INDEX thread_items_search_passages ON thread_items (id DESC) WHERE kind IN ('user_message', 'agent_message', 'step_result', 'arrival');
