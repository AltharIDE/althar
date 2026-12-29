/*
 * Which message of a thread's queue tells the person's answer to a question whose agent had gone: kept on the question's call
 * from now on (`toldAs`, the runtime's policy/permissions/questions.ts), as the message is queued, so a session that carries
 * the thread on isn't told the answer twice. A message still waiting from before is found here by its words, once.
 *
 * Two questions may have been answered in the same words. The queue is told in order, so the messages still waiting tell the
 * latest of those answers: each message is given to one question, the newest to the newest.
 */
const OPENING = 'Earlier in this thread, the agent then on it asked the person a question. The person answered:\n'

export const statements: ReadonlyArray<string> = [
  `WITH waiting AS MATERIALIZED (
      SELECT id, thread_id, body, accepted_at, row_number() OVER (PARTITION BY thread_id, body ORDER BY sequence DESC) AS nth
      FROM user_inputs
      WHERE state IN ('queued', 'noted') AND sender_kind = 'internal' AND substr(body, 1, ${OPENING.length}) = '${OPENING}'),
    answered AS MATERIALIZED (
      SELECT a.id, a.thread_id, a.answered_at, '${OPENING}' || (
        SELECT group_concat((f.value ->> '$.question') || ' ' || coalesce((
            SELECT nullif(concat_ws(', ',
              (SELECT group_concat((SELECT o.value ->> '$.label' FROM json_each(f.value, '$.options') o
                  WHERE o.value ->> '$.value' = v.value ORDER BY o.key LIMIT 1), ', ' ORDER BY v.key)
                FROM json_each(n.value, '$.values') v),
              nullif(n.value ->> '$.words', '')), '')
            FROM json_each(a.payload, '$.answers') n WHERE n.key = f.value ->> '$.id' LIMIT 1), '(no answer)'), char(10) ORDER BY f.key)
        FROM json_each(a.payload, '$.fields') f) AS body
      FROM attention_requests a
      WHERE a.thread_id IN (SELECT thread_id FROM waiting) AND a.kind = 'question' AND a.state = 'answered'
        AND json_type(a.payload, '$.answers') = 'object' AND a.payload ->> '$.waitsForPlace' IS NULL),
    asked AS MATERIALIZED (
      SELECT id, thread_id, body, row_number() OVER (PARTITION BY thread_id, body ORDER BY answered_at DESC, id DESC) AS nth
      FROM answered
      WHERE answered_at <= (SELECT max(w.accepted_at) FROM waiting w WHERE w.thread_id = answered.thread_id AND w.body = answered.body))
  UPDATE attention_requests SET payload = json_set(payload, '$.toldAs', told.input_id)
  FROM (SELECT asked.id AS question_id, waiting.id AS input_id FROM asked
    JOIN waiting ON waiting.thread_id = asked.thread_id AND waiting.body = asked.body AND waiting.nth = asked.nth) AS told
  WHERE attention_requests.id = told.question_id`,
]
