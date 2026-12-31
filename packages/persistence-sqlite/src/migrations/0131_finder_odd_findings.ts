/*
 * A step's report whose findings hold something that isn't one, as a word where a finding goes, is found by the rest of
 * what it says. Read as JSON, such a word failed the whole batch it was in, so the index stopped there for good and what
 * was said after it was never found.
 */
export const statements: ReadonlyArray<string> = [
  'DROP VIEW finder_said_source',
  `CREATE VIEW finder_said_source AS SELECT i.id AS source_id, i.project_id, t.id AS thread_id, t.task_id, i.id AS item_id,
      trim(coalesce(json_extract(i.content, '$.text'), json_extract(i.content, '$.summary'), '') || char(10) ||
        coalesce((SELECT group_concat(coalesce(json_extract(f.value, '$.title') || ' ', '') || json_extract(f.value, '$.claim'), char(10))
          FROM json_each(i.content, '$.findings') f WHERE f.type = 'object'), ''), char(10)) AS title,
      coalesce(json_extract(i.content, '$.built'), '') AS body, coalesce(k.title, 'Conversation') AS ref,
      NULL AS url, i.created_at AS changed_at, '' AS state
    FROM thread_items i JOIN threads t ON t.id = i.thread_id AND t.kind IN ('task', 'coordinator')
      LEFT JOIN tasks k ON k.id = t.task_id LEFT JOIN user_inputs u ON u.id = i.user_input_id
    WHERE i.undone_at IS NULL AND i.kind IN ('user_message', 'agent_message', 'step_result', 'arrival')
      AND (i.kind != 'user_message' OR u.state IN ('queued', 'delivered'))`,
]
