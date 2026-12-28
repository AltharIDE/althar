-- 0080_key_reads: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
CREATE INDEX thread_items_by_delivery ON thread_items (delivery_id, kind) WHERE delivery_id IS NOT NULL;

-- statement 2
CREATE INDEX turn_deliveries_with_heads ON turn_deliveries (thread_id, delivered_at) WHERE heads IS NOT NULL;

-- statement 3
CREATE INDEX thread_items_task_cards ON thread_items (json_extract(content, '$.taskId')) WHERE kind = 'task';

-- statement 4
CREATE INDEX decisions_answered ON decisions (decided_by_actor_id, decided_at) WHERE permission_request_id IS NOT NULL;

-- statement 5
CREATE INDEX thread_items_setups ON thread_items (kind) WHERE kind = 'setup';

-- statement 6
CREATE INDEX thread_items_runs ON thread_items (kind) WHERE kind = 'run';
