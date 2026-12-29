-- Every agent on its way as the store has it, each on its thread: a step of a running run on an agent, a round its lead was
-- asked about, an agent starting; not of a task that ended, whose stale records hold no place.
SELECT task_id, thread_id, review, helper FROM (
SELECT r.task_id, CASE WHEN n.node_key = 'review' THEN s.id ELSE t.id END AS thread_id, n.node_key = 'review' AS review,
  NULL AS helper
FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
JOIN node_attempts a ON a.node_id = n.id
JOIN threads t ON t.task_id = r.task_id AND t.kind = 'task'
LEFT JOIN threads s ON s.task_id = r.task_id AND s.kind = 'step' AND s.node_key = 'review'
WHERE r.state = 'running' AND a.state IN ('admitted', 'running') AND n.node_key IN ('implement', 'settle', 'review')
  -- Reserve startup until a turn takes over this admission. Resuming can reuse the attempt and the session.
  AND (a.state = 'admitted' OR (EXISTS (
    SELECT 1 FROM provider_sessions p WHERE p.id = a.provider_session_id AND p.state = 'active'
  ) AND NOT EXISTS (
    SELECT 1 FROM record_events requested
    WHERE requested.aggregate_type = 'turn_delivery' AND requested.type = 'turn_delivery.requested'
      AND requested.aggregate_id = (
        SELECT d.id FROM turn_deliveries d WHERE d.provider_session_id = a.provider_session_id
          AND d.requested_at >= a.admitted_at ORDER BY d.rowid DESC LIMIT 1
      )
      AND requested.sequence > coalesce((
        SELECT admitted.sequence FROM record_events admitted
        WHERE admitted.aggregate_type = 'node_attempt' AND admitted.aggregate_id = a.id
          AND admitted.type IN ('node_attempt.admitted', 'node_attempt.resumed', 'node_attempt.external_ready')
        ORDER BY admitted.sequence DESC LIMIT 1
      ), 0)
  )))
UNION ALL
SELECT c.task_id, t.id, 0, NULL FROM conflict_resolutions c JOIN threads t ON t.task_id = c.task_id AND t.kind = 'task'
WHERE c.state = 'resolving' AND c.waiting IS NULL
  -- A round reserves its place until the turn carrying its ask takes over.
  AND NOT EXISTS (SELECT 1 FROM user_inputs i JOIN turn_delivery_inputs di ON di.user_input_id = i.id
    WHERE i.thread_id = t.id AND i.sequence = c.asked_sequence)
UNION ALL
-- A helper starting takes a place of its own, by its thread (ADR-087).
SELECT h.task_id, h.id, h.kind = 'step' AND coalesce(h.node_key, '') NOT LIKE 'helper:%',
  CASE WHEN h.node_key LIKE 'helper:%' THEN h.id END
FROM provider_sessions p JOIN threads h ON h.id = p.thread_id
WHERE p.state = 'starting' AND h.kind IN ('task', 'step') AND h.task_id IS NOT NULL
) u
WHERE NOT EXISTS (SELECT 1 FROM tasks k WHERE k.id = u.task_id AND (k.state IN ('done', 'abandoned')
  OR (SELECT state FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1) = 'suspended'))
