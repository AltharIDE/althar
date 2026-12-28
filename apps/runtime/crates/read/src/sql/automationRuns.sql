SELECT o.id, o.cause, o.slot, o.subject, o.subject_title, o.state, o.reason, o.due_at, o.fired_at, o.task_id,
  h.id AS thread_id, k.title,
  EXISTS (SELECT 1 FROM attention_requests a WHERE a.task_id = k.id AND a.state = 'open') AS waiting
FROM automation_occurrences o
LEFT JOIN tasks k ON k.id = o.task_id LEFT JOIN threads h ON h.task_id = o.task_id AND h.kind = 'task'
WHERE o.automation_id = ?1
  AND NOT (o.subject = '' AND o.state = 'made' AND o.reason IS NULL
    AND EXISTS (SELECT 1 FROM automation_occurrences s WHERE s.automation_id = o.automation_id AND s.slot = o.slot AND s.subject <> ''))
ORDER BY o.fired_at DESC, o.rowid DESC LIMIT ?2
