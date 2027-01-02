-- A task as its card is worked out from it (packages/runtime/src/read/queries/standing.ts): its plan, its latest run and what
-- of it waits, on the device ?2.
SELECT k.project_id, t.id AS thread_id, k.title, k.slug, k.state, k.settled_at, k.kept_at, k.created_at,
  CASE WHEN w.branched_at IS NULL THEN NULL ELSE w.branch END AS branch,
  p.id AS plan_id, p.state AS plan_state, p.parameters, p.starts_at, p.proposed_at,
  r.state AS run_state, r.created_at AS run_at, r.plan_id AS run_plan,
  -- Its latest attempt: carried on after a stop, the run is timed from there, not across the time it stood still.
  -- Settled, it is timed to when it settled: from the last attempt before that, not one of a later run that came to nothing.
  CASE WHEN k.settled_at IS NOT NULL AND r.state <> 'running' AND r.created_at > k.settled_at
    THEN (SELECT max(ra.started_at) FROM run_attempts ra JOIN runs rr ON rr.id = ra.run_id
      WHERE rr.task_id = k.id AND ra.started_at <= k.settled_at)
    ELSE (SELECT max(started_at) FROM run_attempts WHERE run_id = r.id) END AS attempt_at,
  (SELECT n.node_key FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
    WHERE e.run_id = r.id AND a.state IN ('admitted', 'running', 'held') ORDER BY a.admitted_at DESC LIMIT 1) AS step,
  -- Its Ship's stop past its push, kept on its run as it gets there.
  CASE WHEN r.state = 'running' THEN json_extract(r.parameters, '$.ships.at') END AS ship_at,
  -- A step held until an agent's usage limit resets, or until a place among the agents at work here frees.
  (SELECT a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
    WHERE e.run_id = r.id AND a.state = 'held' ORDER BY a.admitted_at DESC LIMIT 1) AS held,
  (SELECT a.hold_reason FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
    WHERE e.run_id = r.id AND a.state = 'held' ORDER BY a.admitted_at DESC LIMIT 1) AS held_for,
  -- A conflict, or the checks on one, its lead is to be asked about once it has a place.
  (SELECT count(*) FROM conflict_resolutions c WHERE c.task_id = k.id AND c.state = 'resolving' AND c.waiting IS NOT NULL)
    AS round_waits,
  -- An answer kept until its agent has a place to carry on.
  (SELECT count(*) FROM attention_requests x WHERE x.task_id = k.id AND x.kind = 'question' AND x.state = 'answered'
    AND json_extract(x.payload, '$.waitsForPlace') IS NOT NULL) AS answers_wait,
  -- A turn of its lead or reviewer that waits for a place.
  (SELECT count(*) FROM threads h WHERE h.task_id = k.id AND h.waits_for_place IS NOT NULL) AS turn_waits,
  -- Whether it works Local, in its repositories' own checkouts here (ADR-091).
  (SELECT count(*) FROM folders lw WHERE lw.task_id = k.id AND lw.device_id = ?2 AND lw.kind = 'checkout')
    AS local,
  k.shelf, k.artifact_chat, k.artifact_canvas_id,
  -- The branch its work goes into, where it isn't the default (ADR-093): its first repository's that says one.
  (SELECT tw.toward FROM folders tw JOIN repository_bindings tb ON tb.id = tw.binding_id
    WHERE tw.task_id = k.id AND tw.device_id = ?2 AND tw.toward IS NOT NULL
    ORDER BY tb.created_at, tb.rowid LIMIT 1) AS toward,
  -- The task a lead started it from, where one did (ADR-097): its card says "started by" it.
  k.parent_task_id AS parent_id,
  (SELECT pk.slug FROM tasks pk WHERE pk.id = k.parent_task_id) AS parent_slug,
  (SELECT pk.title FROM tasks pk WHERE pk.id = k.parent_task_id) AS parent_title,
  (SELECT pt.id FROM threads pt WHERE pt.task_id = k.parent_task_id AND pt.kind = 'task') AS parent_thread,
  (SELECT count(*) FROM attention_requests x WHERE x.task_id = k.id AND x.state = 'open') + 
  (SELECT count(*) FROM issue_drafts wd JOIN threads wt ON wt.id = wd.thread_id
    WHERE wt.task_id = k.id AND wd.state IN ('pending', 'failed', 'uncertain')) + (SELECT count(*) FROM issue_changes wc JOIN threads wct ON wct.id = wc.thread_id
    WHERE wct.task_id = k.id AND wc.proposed_by = 'lead' AND wc.state IN ('pending', 'failed')) AS waiting,
  (SELECT count(*) FROM issue_drafts wd JOIN threads wt ON wt.id = wd.thread_id
    WHERE wt.task_id = k.id AND wd.state IN ('pending', 'failed', 'uncertain')) AS issue_drafts,
  (SELECT count(*) FROM issue_changes wc JOIN threads wct ON wct.id = wc.thread_id
    WHERE wct.task_id = k.id AND wc.proposed_by = 'lead' AND wc.state IN ('pending', 'failed')) AS issue_changes,
  (SELECT s.id FROM threads s WHERE s.task_id = k.id AND s.kind = 'step' AND s.node_key = 'review' LIMIT 1) AS review,
  (SELECT agent_id FROM provider_sessions WHERE thread_id = t.id ORDER BY started_at DESC LIMIT 1) AS lead,
  (SELECT model FROM provider_sessions WHERE thread_id = t.id ORDER BY started_at DESC LIMIT 1) AS lead_model,
  (SELECT effort FROM provider_sessions WHERE thread_id = t.id ORDER BY started_at DESC LIMIT 1) AS lead_effort,
  (SELECT min(started_at) FROM provider_sessions WHERE thread_id = t.id) AS first_session,
  -- When its last agent went: for a moment after, with nothing that says why, the next is on its way (DEV-173).
  (SELECT max(s.ended_at) FROM provider_sessions s JOIN threads h ON h.id = s.thread_id WHERE h.task_id = k.id)
    AS last_ended,
  (SELECT s.id FROM threads s WHERE s.task_id = k.id AND s.kind = 'step' AND s.node_key = 'review' LIMIT 1) AS review,
  -- Whether its lead has had a turn yet: before its first, no agent has worked on it.
  (SELECT count(*) FROM turn_deliveries d WHERE d.thread_id = t.id) AS turns,
  -- Its folder being set up (Setups.ts): whether by the setup kept for its repository (1), else the install its
  -- lockfile names (0); null for none under way. Begun since its lead's last turn was asked for, as its folder opens
  -- again on its worker when it is resumed: what its next turn waits for, never one left open from before.
  (SELECT json_extract(i.content, '$.kept') FROM thread_items i WHERE i.thread_id = t.id AND i.kind = 'setup'
    AND json_extract(i.content, '$.ended') IS NULL
    AND i.created_at >= coalesce((SELECT max(d.requested_at) FROM turn_deliveries d WHERE d.thread_id = t.id), '')
    ORDER BY i.sequence DESC LIMIT 1) AS setting_up,
  -- A step admitted and not yet running, or a session still starting: its agent is on its way.
  (SELECT count(*) FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
    WHERE e.run_id = r.id AND a.state = 'admitted')
  + (SELECT count(*) FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
    WHERE h.task_id = k.id AND s.state = 'starting') AS starting
FROM tasks k
JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
LEFT JOIN folders w ON w.id = (SELECT f.id FROM folders f JOIN repository_bindings fb ON fb.id = f.binding_id WHERE f.task_id = k.id AND f.device_id = ?2 ORDER BY fb.created_at, fb.rowid LIMIT 1)
-- Its plan; discarded before it began, the one it was discarded with, which discarding declined: its card keeps it.
LEFT JOIN task_plans p ON p.id = (
  SELECT id FROM task_plans
  WHERE task_id = k.id AND (state IN ('proposed', 'accepted') OR (k.state = 'abandoned' AND state = 'declined'))
  ORDER BY state IN ('proposed', 'accepted') DESC, proposed_at DESC LIMIT 1)
LEFT JOIN runs r ON r.id = (SELECT id FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1)
WHERE k.id = ?1
