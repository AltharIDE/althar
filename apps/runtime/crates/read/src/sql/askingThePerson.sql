-- Of these sessions, those whose turn waits on the person, and so lets go of its place. An open call can outlive its session,
-- or be set aside. By each session's own requests, and its project's open ones: a thread asks this each time it opens.
SELECT provider_session_id FROM attention_requests
WHERE provider_session_id IN (SELECT value FROM json_each(?1)) AND kind = 'question'
  AND (state = 'open' OR (state = 'answered' AND json_extract(payload, '$.waitsForPlace') IS NOT NULL))
UNION
SELECT s.id FROM provider_sessions s
  CROSS JOIN attention_requests q ON q.project_id = s.project_id AND q.state = 'open' AND q.kind = 'permission'
  CROSS JOIN permission_requests r ON r.id = q.permission_request_id AND r.provider_session_id = s.id
WHERE s.id IN (SELECT value FROM json_each(?1)) AND coalesce(json_extract(q.payload, '$.setAside'), 0) != 1
