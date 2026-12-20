-- 0096_home_events: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE INDEX thread_items_home_events ON thread_items (created_at DESC, sequence DESC) WHERE kind = 'step_result' OR (kind = 'notice' AND json_extract(content, '$.about') = 'stall');
