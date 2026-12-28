CASE WHEN EXISTS (SELECT 1 FROM change_log_of o WHERE o.cursor = c.cursor)
    THEN (SELECT o.thread_id FROM change_log_of o WHERE o.cursor = c.cursor) ELSE CASE c.aggregate_type
  WHEN 'thread' THEN c.aggregate_id
  WHEN 'thread_item' THEN (SELECT thread_id FROM thread_items WHERE id = c.aggregate_id)
  WHEN 'turn_delivery' THEN (SELECT thread_id FROM turn_deliveries WHERE id = c.aggregate_id)
  WHEN 'provider_session' THEN (SELECT thread_id FROM provider_sessions WHERE id = c.aggregate_id)
  WHEN 'user_input' THEN (SELECT thread_id FROM user_inputs WHERE id = c.aggregate_id)
  WHEN 'permission_request' THEN (SELECT s.thread_id FROM permission_requests r
    JOIN provider_sessions s ON s.id = r.provider_session_id WHERE r.id = c.aggregate_id)
  WHEN 'attention_request' THEN (SELECT t.id FROM attention_requests x
  JOIN threads t ON t.task_id = x.task_id AND t.kind = 'task' WHERE x.id = c.aggregate_id)
  WHEN 'folder' THEN (SELECT t.id FROM folders x
  JOIN threads t ON t.task_id = x.task_id AND t.kind = 'task' WHERE x.id = c.aggregate_id)
  WHEN 'task' THEN (SELECT id FROM threads WHERE task_id = c.aggregate_id AND kind = 'task')
  WHEN 'card' THEN (SELECT id FROM threads WHERE task_id = c.aggregate_id AND kind = 'task')
  WHEN 'external_link' THEN (SELECT t.id FROM external_links x
  JOIN threads t ON t.task_id = x.task_id AND t.kind = 'task' WHERE x.id = c.aggregate_id)
  WHEN 'issue_draft' THEN (SELECT thread_id FROM issue_drafts WHERE id = c.aggregate_id)
  WHEN 'issue_change' THEN (SELECT thread_id FROM issue_changes WHERE id = c.aggregate_id)
  WHEN 'review_draft' THEN (SELECT thread_id FROM review_drafts WHERE id = c.aggregate_id)
  WHEN 'run' THEN (SELECT t.id FROM runs x
  JOIN threads t ON t.task_id = x.task_id AND t.kind = 'task' WHERE x.id = c.aggregate_id)
  WHEN 'node_attempt' THEN (SELECT t.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
    JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
    JOIN threads t ON t.task_id = r.task_id AND t.kind = 'task' WHERE a.id = c.aggregate_id)
END END
