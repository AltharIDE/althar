/*
 * Keys kept in JSON, as columns (docs/plans/refactor.md, 2.4): what finds a row by one reads a column an index holds,
 * not every row's JSON.
 *
 * A thread item's subject is the record a card stands for, by the field of its content that names it (the runtime's
 * `itemContent.ts`): a task's card and an artifact its task, an issue or review draft's card its draft, issue changes
 * their record, an automation's card its automation, a question its call. Its index takes the place of the one on a
 * task card's JSON.
 *
 * A call's thread and the session that asked it, which a question's payload names, are the call's own columns.
 *
 * Each is filled here from the JSON as it stands, reading only the kinds that have one, and written beside the JSON from
 * here on. The JSON keeps them too, for a release: what still reads them there reads them as before, and a later
 * migration drops them once nothing does. A build from before this never opens the store after it
 * (`DatabaseSchemaTooNew`): it opens the copy made before this ran (this package's ARCHITECTURE.md, Updates).
 */

/** The field of an item's content that names what it stands for, by its kind. */
const subjects = [
  ['task', 'taskId'],
  ['artifact', 'taskId'],
  ['issue_draft', 'draftId'],
  ['review_draft', 'draftId'],
  ['issue_changes', 'changesId'],
  ['automation', 'automationId'],
  ['question', 'attentionId'],
] as const

/** A key in a JSON column: text, never empty, or nothing. */
const key = (column: string, path: string) =>
  `CASE WHEN json_type(${column}, '${path}') = 'text' THEN nullif(json_extract(${column}, '${path}'), '') END`

export const statements: ReadonlyArray<string> = [
  'ALTER TABLE thread_items ADD COLUMN subject_id TEXT',
  `UPDATE thread_items SET subject_id = CASE kind ${subjects.map(([kind, field]) => `WHEN '${kind}' THEN ${key('content', `$.${field}`)}`).join(' ')} END
    WHERE kind IN (${subjects.map(([kind]) => `'${kind}'`).join(', ')})`,
  'DROP INDEX thread_items_task_cards',
  'CREATE INDEX thread_items_by_subject ON thread_items (subject_id) WHERE subject_id IS NOT NULL',
  'ALTER TABLE attention_requests ADD COLUMN thread_id TEXT',
  'ALTER TABLE attention_requests ADD COLUMN provider_session_id TEXT',
  `UPDATE attention_requests SET thread_id = ${key('payload', '$.threadId')}, provider_session_id = ${key('payload', '$.sessionId')}
    WHERE json_type(payload, '$.threadId') = 'text' OR json_type(payload, '$.sessionId') = 'text'`,
  'CREATE INDEX attention_requests_by_thread ON attention_requests (thread_id) WHERE thread_id IS NOT NULL',
  'CREATE INDEX attention_requests_by_session ON attention_requests (provider_session_id) WHERE provider_session_id IS NOT NULL',
]
