import { randomUUID } from 'node:crypto'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

/** Exchanges written behind the first one: "Question 1", "History turn 1" and up, the replies of a few heights. */
export const TURNS = 200
const hex = () => randomUUID().replaceAll('-', '')
/** What was asked and answered in the `i`th exchange. */
export type Exchange = (i: number) => { readonly asked: string; readonly answered: string }

const history: Exchange = (i) => ({
  asked: `Question ${i}`,
  answered: [`History turn ${i}`, ...Array.from({ length: i % 4 }, (_, line) => `A kept line ${line + 1} of a long conversation.`)].join(
    '\n\n',
  ),
})

/** Writes a long past in the coordinator's thread of the app closed on `home`, whose first message the person has sent. */
export const seedHistory = (home: string, turns = TURNS, exchange = history) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  const said = store.prepare('SELECT author_actor_id AS author, disposition, state FROM user_inputs LIMIT 1').get()!
  const { id, project_id } = store
    .prepare(`SELECT id, project_id FROM threads WHERE id = (SELECT thread_id FROM user_inputs LIMIT 1)`)
    .get()!
  const [thread, project] = [String(id), String(project_id)]
  let next = Number(store.prepare('SELECT coalesce(max(sequence), 0) AS n FROM thread_items WHERE thread_id = ?').get(thread)?.n)
  let asked = Number(store.prepare('SELECT coalesce(max(sequence), 0) AS n FROM user_inputs WHERE thread_id = ?').get(thread)?.n)
  const at = new Date().toISOString()
  for (let i = 1; i <= turns; i++) {
    const { asked: body, answered: text } = exchange(i)
    const input = `input_${hex()}`
    store
      .prepare(
        'INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, disposition, body, author_actor_id, state, accepted_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
      )
      .run(input, project, thread, ++asked, `cmd_${hex()}`, String(said.disposition), body, String(said.author), String(said.state), at)
    const item = store.prepare(
      'INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, user_input_id, content, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)',
    )
    item.run(`item_${hex()}`, project, thread, ++next, 'user_message', input, JSON.stringify({ text: body }), at)
    item.run(`item_${hex()}`, project, thread, ++next, 'agent_message', null, JSON.stringify({ text }), at)
  }
  store.close()
}
