SELECT i.id, i.sequence, i.kind, i.content, s.agent_id, i.delivery_id,
          -- The model the item's turn ran on, as its delivery recorded it; a session's own is what it is on now,
          -- so an earlier round would take the name of the model it moved to. Else the session's, as before.
          COALESCE(d.model, s.model) AS model,
          u.state AS input_state, u.held_for_person AS input_held, u.disposition, u.dictated, i.created_at,
          EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries td ON td.id = di.delivery_id
            WHERE di.user_input_id = u.id AND td.state IN ('pending', 'delivered')) AS input_claimed,
          -- Queued, and the thread's last start since it was written failed, with no session since, live or not, and
          -- no wait for its worker said since: nothing reads it now.
          CASE WHEN u.state = 'queued' THEN EXISTS (SELECT 1 FROM thread_items f
            WHERE f.thread_id = i.thread_id AND f.kind = 'notice' AND json_extract(f.content, '$.startFailed') IS NOT NULL
              AND f.created_at >= u.accepted_at
              AND NOT EXISTS (SELECT 1 FROM thread_items w WHERE w.thread_id = f.thread_id AND w.kind = 'notice'
                AND w.sequence > f.sequence AND json_extract(w.content, '$.waitsForWorker') IS NOT NULL)
              AND NOT EXISTS (SELECT 1 FROM provider_sessions ps WHERE ps.thread_id = f.thread_id
                AND (ps.started_at > f.created_at OR ps.state IN ('starting', 'active', 'waiting_approval', 'cancelling'))))
            -- Or, as before starts that failed said so: the thread's last session failed to start after it was written. Not one
            -- whose worker was taken, which waits for it again; nor one a wait for its worker was said after.
            OR EXISTS (SELECT 1 FROM provider_sessions ps WHERE ps.id = (SELECT id FROM provider_sessions
                WHERE thread_id = i.thread_id ORDER BY started_at DESC, rowid DESC LIMIT 1)
              AND ps.state = 'failed' AND ps.ended_at >= u.accepted_at
              AND NOT EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'provider_session' AND e.aggregate_id = ps.id
                AND e.type = 'provider_session.failed' AND json_extract(e.payload, '$.workerTaken') = 1)
              AND NOT EXISTS (SELECT 1 FROM thread_items w WHERE w.thread_id = i.thread_id AND w.kind = 'notice'
                AND w.created_at >= ps.ended_at AND json_extract(w.content, '$.waitsForWorker') IS NOT NULL)) END
            AS input_unsent,
          (SELECT d.outcome FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
            WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
            ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS decision,
          (SELECT d.rule FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
            WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
            ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS rule,
          (SELECT d.reason FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
            WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
            ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS reason,
          (SELECT CASE d.decided_by_actor_id WHEN ?2 THEN 'rules' WHEN ?3 THEN 'coordinator' ELSE 'person' END
            FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
            WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
            ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS decided_by,
          -- Where the person answered a call that asked, or a question: the client it came over, and its device. None for
          -- what Althar decided, or for an answer from before decisions kept where they came from.
          CASE i.kind WHEN 'tool_call' THEN
            (SELECT CASE WHEN d.sender_kind IN ('window', 'paired_device', 'socket', 'command_line') AND v.id IS NOT NULL
  THEN json_object('kind', d.sender_kind, 'deviceId', v.id, 'device', v.name) END FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
              LEFT JOIN devices v ON v.id = d.sender_device_id
              WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
              ORDER BY d.decided_at DESC, d.id DESC LIMIT 1)
          WHEN 'question' THEN
            (SELECT CASE WHEN d.sender_kind IN ('window', 'paired_device', 'socket', 'command_line') AND v.id IS NOT NULL
  THEN json_object('kind', d.sender_kind, 'deviceId', v.id, 'device', v.name) END FROM decisions d LEFT JOIN devices v ON v.id = d.sender_device_id
              WHERE d.attention_request_id = q.id ORDER BY d.decided_at DESC, d.id DESC LIMIT 1)
          END AS answered_from,
          q.state AS question_state, q.payload AS question_payload,
          -- A draft's revision, as its row has it, whatever wrote it: what Post and File send, read here rather than from the card.
          coalesce(idr.revision, rdr.revision) AS draft_revision,
          -- An agent's tool call that asks the person is the question it asks, which stands in its place.
          (x.tool_call_id IS NOT NULL) AS asks
        FROM thread_items i
        LEFT JOIN (SELECT provider_session_id, json_extract(content, '$.toolCallId') AS tool_call_id FROM thread_items
          WHERE thread_id = ?1 AND kind = 'question') x
          ON i.kind = 'tool_call' AND x.provider_session_id = i.provider_session_id AND x.tool_call_id = i.tool_call_id
        LEFT JOIN attention_requests q ON i.kind = 'question' AND q.id = i.subject_id
        LEFT JOIN issue_drafts idr ON i.kind = 'issue_draft' AND idr.id = i.subject_id
        LEFT JOIN review_drafts rdr ON i.kind = 'review_draft' AND rdr.id = i.subject_id
        LEFT JOIN turn_deliveries d ON d.id = i.delivery_id
        LEFT JOIN provider_sessions s ON s.id = i.provider_session_id
        LEFT JOIN user_inputs u ON u.id = i.user_input_id
        WHERE i.thread_id = ?1
          AND i.undone_at IS NULL
