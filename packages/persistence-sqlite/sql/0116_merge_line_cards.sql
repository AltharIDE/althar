-- 0116_merge_line_cards: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE INDEX thread_items_merge_lines ON thread_items (project_id) WHERE kind = 'merge_line';
