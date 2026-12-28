SELECT k.id, k.project_id, k.title, k.slug, t.id AS thread_id, k.state, CASE WHEN w.branched_at IS NULL THEN NULL ELSE w.branch END AS branch,
  (SELECT s.agent_id FROM provider_sessions s WHERE s.thread_id = t.id AND s.state IN ('starting', 'active', 'waiting_approval', 'cancelling')
    ORDER BY s.started_at DESC LIMIT 1) AS agent_id,
  (SELECT count(*) FROM attention_requests a WHERE a.task_id = k.id AND a.state = 'open') + ((SELECT count(*) FROM issue_drafts wd JOIN threads wt ON wt.id = wd.thread_id
    WHERE wt.task_id = k.id AND wd.state IN ('pending', 'failed', 'uncertain')) + (SELECT count(*) FROM issue_changes wc JOIN threads wct ON wct.id = wc.thread_id
    WHERE wct.task_id = k.id AND wc.proposed_by = 'lead' AND wc.state IN ('pending', 'failed'))) AS waiting,
  k.created_at
FROM tasks k
JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
LEFT JOIN folders w ON w.id = (SELECT f.id FROM folders f JOIN repository_bindings fb ON fb.id = f.binding_id WHERE f.task_id = k.id AND f.device_id = ?1 ORDER BY fb.created_at, fb.rowid LIMIT 1)
WHERE k.project_id = ?2
ORDER BY k.created_at DESC, k.id DESC
