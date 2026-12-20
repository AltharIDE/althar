-- 0038_round_openers: generated from src/migrations by scripts/sql.ts. Do not edit; a migration main has never changes.
-- Each statement follows its `-- statement <n>` line and runs as its text up to its last `;`, as the migration has it.

-- statement 1
WITH firsts AS (
  SELECT a.id AS attempt_id, a.provider_session_id AS session_id, a.admitted_at,
    (SELECT max(p.ended_at) FROM runs p WHERE p.task_id = r.task_id AND p.created_at < r.created_at) AS after
  FROM node_attempts a
  JOIN nodes n ON n.id = a.node_id
  JOIN workflow_executions e ON e.id = n.execution_id
  JOIN runs r ON r.id = e.run_id
  WHERE r.plan_id IS NULL AND n.node_key = 'implement' AND n.iteration = 0 AND a.attempt_number = 1
    AND a.provider_session_id IS NOT NULL
    AND NOT EXISTS (SELECT 1 FROM turn_deliveries m WHERE m.node_attempt_id = a.id)
),
openers AS (
  SELECT f.attempt_id, (
    SELECT t.id FROM turn_deliveries t
    WHERE t.provider_session_id = f.session_id AND t.node_attempt_id IS NULL
      AND t.requested_at >= f.after AND t.requested_at <= f.admitted_at
    ORDER BY t.requested_at DESC, t.rowid DESC LIMIT 1
  ) AS delivery_id
  FROM firsts f WHERE f.after IS NOT NULL
)
UPDATE turn_deliveries SET node_attempt_id = (SELECT o.attempt_id FROM openers o WHERE o.delivery_id = turn_deliveries.id)
WHERE id IN (SELECT delivery_id FROM openers WHERE delivery_id IS NOT NULL);
