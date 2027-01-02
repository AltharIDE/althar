INSERT INTO change_log_of (cursor, task_id, thread_id)
  SELECT c.cursor, CASE WHEN c.project_id IS NULL THEN NULL ELSE CASE c.aggregate_type
  WHEN 'task' THEN c.aggregate_id
  WHEN 'task_plan' THEN (SELECT task_id FROM task_plans WHERE id = c.aggregate_id)
  WHEN 'run' THEN (SELECT task_id FROM runs WHERE id = c.aggregate_id)
  WHEN 'run_attempt' THEN (SELECT r.task_id FROM run_attempts a JOIN runs r ON r.id = a.run_id WHERE a.id = c.aggregate_id)
  WHEN 'workflow_execution' THEN (SELECT r.task_id FROM workflow_executions e JOIN runs r ON r.id = e.run_id WHERE e.id = c.aggregate_id)
  WHEN 'node' THEN (SELECT r.task_id FROM nodes n JOIN workflow_executions e ON e.id = n.execution_id
    JOIN runs r ON r.id = e.run_id WHERE n.id = c.aggregate_id)
  WHEN 'node_attempt' THEN (SELECT r.task_id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
  JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id WHERE a.id = c.aggregate_id)
  WHEN 'folder' THEN (SELECT task_id FROM folders WHERE id = c.aggregate_id)
  WHEN 'thread' THEN (SELECT task_id FROM threads WHERE id = c.aggregate_id)
  WHEN 'thread_item' THEN (SELECT coalesce(h.task_id, CASE WHEN i.kind = 'task' THEN i.subject_id END)
    FROM thread_items i JOIN threads h ON h.id = i.thread_id WHERE i.id = c.aggregate_id)
  WHEN 'user_input' THEN (SELECT task_id FROM threads WHERE id = (SELECT thread_id FROM user_inputs WHERE id = c.aggregate_id))
  WHEN 'turn_delivery' THEN (SELECT task_id FROM threads WHERE id = (SELECT thread_id FROM turn_deliveries WHERE id = c.aggregate_id))
  WHEN 'provider_session' THEN (SELECT task_id FROM threads WHERE id = (SELECT thread_id FROM provider_sessions WHERE id = c.aggregate_id))
  WHEN 'permission_request' THEN (SELECT task_id FROM threads WHERE id = (SELECT s.thread_id FROM permission_requests r
    JOIN provider_sessions s ON s.id = r.provider_session_id WHERE r.id = c.aggregate_id))
  WHEN 'attention_request' THEN (SELECT task_id FROM attention_requests WHERE id = c.aggregate_id)
  WHEN 'decision' THEN coalesce(
    (SELECT h.task_id FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
      JOIN provider_sessions s ON s.id = r.provider_session_id JOIN threads h ON h.id = s.thread_id WHERE d.id = c.aggregate_id),
    (SELECT a.task_id FROM decisions d JOIN attention_requests a ON a.id = d.attention_request_id WHERE d.id = c.aggregate_id))
  WHEN 'finding' THEN (SELECT r.task_id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
  JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id WHERE a.id = (SELECT review_attempt_id FROM findings WHERE id = c.aggregate_id))
  WHEN 'change_set' THEN (SELECT task_id FROM change_sets WHERE id = c.aggregate_id)
  WHEN 'external_link' THEN (SELECT task_id FROM external_links WHERE id = c.aggregate_id)
  WHEN 'issue_draft' THEN (SELECT task_id FROM threads WHERE id = (SELECT thread_id FROM issue_drafts WHERE id = c.aggregate_id))
  WHEN 'issue_change' THEN (SELECT task_id FROM threads WHERE id = (SELECT thread_id FROM issue_changes WHERE id = c.aggregate_id))
  WHEN 'review_draft' THEN (SELECT task_id FROM review_drafts WHERE id = c.aggregate_id)
  WHEN 'conflict_resolution' THEN (SELECT task_id FROM conflict_resolutions WHERE id = c.aggregate_id)
  WHEN 'errand' THEN (SELECT task_id FROM threads WHERE id = (SELECT thread_id FROM errands WHERE id = c.aggregate_id))
  WHEN 'automation_occurrence' THEN (SELECT task_id FROM automation_occurrences WHERE id = c.aggregate_id)
END END, CASE c.aggregate_type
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
END FROM change_log c WHERE c.cursor = ?
