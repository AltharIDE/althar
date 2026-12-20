-- 0044_lookup_indexes: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE INDEX permission_requests_by_tool_call ON permission_requests (provider_session_id, tool_call_id);

-- statement 2
CREATE INDEX thread_items_questions ON thread_items (thread_id, provider_session_id, json_extract(content, '$.toolCallId')) WHERE kind = 'question';

-- statement 3
CREATE INDEX threads_by_task ON threads (task_id);

-- statement 4
CREATE INDEX turn_deliveries_by_thread ON turn_deliveries (thread_id);
