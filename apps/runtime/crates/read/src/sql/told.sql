SELECT
          EXISTS (SELECT 1 FROM user_inputs i WHERE i.thread_id = ?1 AND i.state = 'queued'
            AND i.sender_kind IN ('window', 'paired_device')
            AND NOT EXISTS (SELECT 1 FROM turn_deliveries d
              WHERE d.id = (SELECT di.delivery_id FROM turn_delivery_inputs di JOIN turn_deliveries l ON l.id = di.delivery_id
                WHERE di.user_input_id = i.id ORDER BY l.requested_at DESC, l.rowid DESC LIMIT 1)
                AND d.state = 'failed'
                -- What goes again by itself: a usage limit's reset, a fresh session for a lost one, a refused prompt shortly,
                -- and a step held for its connection, which carries on once it is back (ADR-060).
                AND coalesce(d.error_class, '') NOT IN ('usage_limit', 'session_lost', 'turn_in_progress')
                AND NOT (d.error_class = 'transient' AND EXISTS (SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                  JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
                  WHERE a.provider_session_id = d.provider_session_id AND r.state = 'running'
                    AND (a.state IN ('admitted', 'running') OR (a.state = 'held' AND a.hold_reason = 'agent_unavailable')))))) AS told,
          (SELECT d.requested_at FROM turn_deliveries d WHERE d.thread_id = ?1 AND d.origin = 'person'
            AND d.state IN ('pending', 'delivered') AND d.ended_at IS NULL
            ORDER BY d.requested_at DESC LIMIT 1) AS taken_since
