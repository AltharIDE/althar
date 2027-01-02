SELECT found.*, v.view AS view FROM (
      SELECT id, project_id, state, created_at, settled_at, kept_at, 1 AS candidate
        -- An artifact's own chat is never a task (ADR-104, "Talking to an artifact"): Home has none of them.
        FROM tasks WHERE project_id = ?1 AND state IN ('open', 'draft') AND artifact_chat = 0
      UNION ALL
      SELECT k.id, k.project_id, k.state, k.created_at, k.settled_at, k.kept_at,
        -- A settled task only returns to Home for work, a call, a review, a reply or changes to ship.
        -- These are necessary signals, leaving the shared card logic to decide whether it actually returns.
        k.settled_at IS NULL
        OR EXISTS (SELECT 1 FROM folders w WHERE w.task_id = k.id AND w.device_id = ?2 AND (
          w.held_at IS NOT NULL OR (w.access = 'write' AND w.state = 'ready' AND
            EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change'))))
        OR EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = k.id AND p.state = 'proposed')
        OR EXISTS (SELECT 1 FROM attention_requests a WHERE a.task_id = k.id AND (
          a.state = 'open' OR (a.kind = 'question' AND a.state = 'answered' AND json_extract(a.payload, '$.waitsForPlace') IS NOT NULL)))
        OR ((SELECT count(*) FROM issue_drafts wd JOIN threads wt ON wt.id = wd.thread_id
    WHERE wt.task_id = k.id AND wd.state IN ('pending', 'failed', 'uncertain')) + (SELECT count(*) FROM issue_changes wc JOIN threads wct ON wct.id = wc.thread_id
    WHERE wct.task_id = k.id AND wc.proposed_by = 'lead' AND wc.state IN ('pending', 'failed'))) > 0
        OR EXISTS (SELECT 1 FROM merge_reviews m WHERE m.task_id = k.id AND m.state IN ('found', 'fixing'))
        OR EXISTS (SELECT 1 FROM conflict_resolutions c WHERE c.task_id = k.id AND c.state = 'resolving')
        OR EXISTS (SELECT 1 FROM runs r JOIN workflow_executions e ON e.run_id = r.id
          JOIN nodes n ON n.execution_id = e.id JOIN node_attempts a ON a.node_id = n.id
          WHERE r.task_id = k.id AND (a.state = 'admitted' OR (a.state = 'held' AND a.hold_reason = 'machine_busy')))
        OR EXISTS (SELECT 1 FROM threads h WHERE h.task_id = k.id AND (
          h.waits_for_place IS NOT NULL
          OR EXISTS (SELECT 1 FROM provider_sessions s WHERE s.thread_id = h.id AND s.state = 'starting')
          OR (h.kind = 'task' AND EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.thread_id = h.id
            AND d.state = 'completed' AND d.delivered_at > k.settled_at))))
        AS candidate
      FROM (
        SELECT id, project_id, state, created_at, settled_at, kept_at FROM tasks WHERE project_id = ?1
          AND state IN ('done', 'abandoned') AND artifact_chat = 0 ORDER BY settled_at DESC, id DESC LIMIT ?3
      ) k WHERE k.state = 'done') found
      LEFT JOIN board_card_views v ON v.task_id = found.id
