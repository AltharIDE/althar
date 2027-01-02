  k.state, k.created_at,
  -- Kept, unless a pull request of its own is open or commits wait for Ship, as its card says.
  CASE WHEN EXISTS (SELECT 1 FROM external_links kl WHERE kl.task_id = k.id AND kl.kind = 'change'
      AND coalesce(kl.state, 'open') = 'open') THEN NULL ELSE k.kept_at END AS kept_at,
  -- Only the coordinator's own turn, which is the one that drafts a task: a lead's turn on another says nothing of its plan.
  EXISTS (SELECT 1 FROM turn_deliveries d
    WHERE d.thread_id = ch.id AND d.requested_at <= k.created_at
      AND coalesce(d.ended_at, '9999') >= k.created_at) AS made_in_turn,
  EXISTS (SELECT 1 FROM turn_deliveries d
    WHERE d.thread_id = ch.id AND d.requested_at <= k.created_at AND d.ended_at IS NULL) AS made_in_open_turn,
  p.state AS plan_state, p.starts_at,
  (SELECT count(*) FROM attention_requests x WHERE x.task_id = k.id AND x.state = 'open') + ((SELECT count(*) FROM issue_drafts wd JOIN threads wt ON wt.id = wd.thread_id
    WHERE wt.task_id = k.id AND wd.state IN ('pending', 'failed', 'uncertain')) + (SELECT count(*) FROM issue_changes wc JOIN threads wct ON wct.id = wc.thread_id
    WHERE wct.task_id = k.id AND wc.proposed_by = 'lead' AND wc.state IN ('pending', 'failed'))) AS waiting,
  (SELECT count(*) FROM review_drafts v WHERE v.task_id = k.id AND v.state IN ('pending', 'failed', 'uncertain')) AS drafted,
  n.state AS run_state,
  (SELECT count(*) FROM node_attempts a JOIN nodes d ON d.id = a.node_id JOIN workflow_executions e ON e.id = d.execution_id
    WHERE e.run_id = n.id AND a.state = 'held') AS held
