-- What waits for a place, a project's or, without one, everything's, from each of its sources (packages/runtime/src/workflow): a step held for one
-- (runs/runs.ts), an answer kept until its agent can carry on (there too), a conflict round (conflicts/changeConflicts.ts),
-- and a turn that waited when Althar stopped (busy/busy.ts). `whose` is 1 for its reviewer's, 2 for a helper's and 3 for its lead's as it settles a review; `subject` is the attempt, the question, the round or the
-- thread that waits.
SELECT 'step' AS kind, r.task_id, CASE n.node_key WHEN 'review' THEN 1 WHEN 'settle' THEN 3 ELSE 0 END AS whose, NULL AS asked, a.output AS waits,
  a.id AS subject, k.project_id,
  3 AS source, a.rowid AS nth
FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
JOIN node_attempts a ON a.node_id = n.id
JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = r.project_id
WHERE k.project_id = ?1 AND r.state = 'running' AND a.state = 'held' AND a.hold_reason = 'machine_busy'
  AND k.state IN ('draft', 'open') AND p.archived_at IS NULL
UNION ALL
SELECT 'answer', q.task_id, t.kind = 'step', 'person', json_extract(q.payload, '$.waitsForPlace'), q.id, k.project_id, 4, q.rowid
FROM attention_requests q JOIN threads t ON t.id = q.thread_id
JOIN tasks k ON k.id = q.task_id JOIN projects p ON p.id = q.project_id
WHERE k.project_id = ?1 AND q.kind = 'question' AND q.state = 'answered' AND json_extract(q.payload, '$.waitsForPlace') IS NOT NULL
  AND k.state IN ('draft', 'open') AND p.archived_at IS NULL
  AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = q.task_id AND r.state = 'suspended'
    AND r.created_at = (SELECT max(created_at) FROM runs WHERE task_id = q.task_id))
UNION ALL
SELECT 'round', c.task_id, 0, NULL, c.waiting, c.id, k.project_id, 2, c.rowid
FROM conflict_resolutions c JOIN tasks k ON k.id = c.task_id JOIN projects p ON p.id = c.project_id
WHERE k.project_id = ?1 AND c.state = 'resolving' AND c.waiting IS NOT NULL AND k.state = 'open' AND p.archived_at IS NULL
UNION ALL
SELECT 'turn', h.task_id,
  CASE WHEN coalesce(h.node_key, '') LIKE 'helper:%' THEN 2 WHEN h.kind = 'step' THEN 1 ELSE 0 END,
  CASE
    WHEN EXISTS (SELECT 1 FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
      WHERE i.thread_id = h.id AND i.state = 'queued' AND a.kind = 'person') THEN 'person'
    WHEN EXISTS (SELECT 1 FROM turn_deliveries d JOIN threads o ON o.id = d.thread_id
      WHERE o.task_id = h.task_id AND d.delivered_at IS NOT NULL) THEN 'underway'
    ELSE 'new'
  END,
  h.waits_for_place, h.id, k.project_id, 1, h.rowid
FROM threads h JOIN tasks k ON k.id = h.task_id JOIN projects p ON p.id = h.project_id
WHERE k.project_id = ?1 AND h.waits_for_place IS NOT NULL AND k.state IN ('draft', 'open', 'done') AND p.archived_at IS NULL
  AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = h.task_id AND r.state = 'suspended'
    AND r.created_at = (SELECT max(created_at) FROM runs WHERE task_id = h.task_id))
  AND h.id NOT IN (SELECT s.thread_id FROM work_items w JOIN provider_sessions s ON s.id = w.subject_id
    JOIN threads t ON t.id = s.thread_id
    WHERE w.state = 'claimed' AND w.kind = 'session_ended' AND s.state <> 'superseded'
      AND t.waits_for_place <= s.ended_at
      AND NOT EXISTS (SELECT 1 FROM provider_sessions n WHERE n.thread_id = s.thread_id AND n.started_at > s.started_at))
-- Those that wait from the same moment go in the order they came to.
ORDER BY source, nth
