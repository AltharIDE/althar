-- 0110_keys_out_of_json: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
ALTER TABLE thread_items ADD COLUMN subject_id TEXT;

-- statement 2
UPDATE thread_items SET subject_id = CASE kind WHEN 'task' THEN CASE WHEN json_type(content, '$.taskId') = 'text' THEN nullif(json_extract(content, '$.taskId'), '') END WHEN 'artifact' THEN CASE WHEN json_type(content, '$.taskId') = 'text' THEN nullif(json_extract(content, '$.taskId'), '') END WHEN 'issue_draft' THEN CASE WHEN json_type(content, '$.draftId') = 'text' THEN nullif(json_extract(content, '$.draftId'), '') END WHEN 'review_draft' THEN CASE WHEN json_type(content, '$.draftId') = 'text' THEN nullif(json_extract(content, '$.draftId'), '') END WHEN 'issue_changes' THEN CASE WHEN json_type(content, '$.changesId') = 'text' THEN nullif(json_extract(content, '$.changesId'), '') END WHEN 'automation' THEN CASE WHEN json_type(content, '$.automationId') = 'text' THEN nullif(json_extract(content, '$.automationId'), '') END WHEN 'question' THEN CASE WHEN json_type(content, '$.attentionId') = 'text' THEN nullif(json_extract(content, '$.attentionId'), '') END END
    WHERE kind IN ('task', 'artifact', 'issue_draft', 'review_draft', 'issue_changes', 'automation', 'question');

-- statement 3
DROP INDEX thread_items_task_cards;

-- statement 4
CREATE INDEX thread_items_by_subject ON thread_items (subject_id) WHERE subject_id IS NOT NULL;

-- statement 5
ALTER TABLE attention_requests ADD COLUMN thread_id TEXT;

-- statement 6
ALTER TABLE attention_requests ADD COLUMN provider_session_id TEXT;

-- statement 7
UPDATE attention_requests SET thread_id = CASE WHEN json_type(payload, '$.threadId') = 'text' THEN nullif(json_extract(payload, '$.threadId'), '') END, provider_session_id = CASE WHEN json_type(payload, '$.sessionId') = 'text' THEN nullif(json_extract(payload, '$.sessionId'), '') END
    WHERE json_type(payload, '$.threadId') = 'text' OR json_type(payload, '$.sessionId') = 'text';

-- statement 8
CREATE INDEX attention_requests_by_thread ON attention_requests (thread_id) WHERE thread_id IS NOT NULL;

-- statement 9
CREATE INDEX attention_requests_by_session ON attention_requests (provider_session_id) WHERE provider_session_id IS NOT NULL;
