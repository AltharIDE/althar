import { randomUUID } from 'node:crypto'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

/* A thread longer than the view, for the specs of how one scrolls. */

const hex = () => randomUUID().replaceAll('-', '')

/** Replies of a few lengths, so pages differ in height as real ones do. */
const reply = (i: number) =>
  [`History turn ${i}`, ...Array.from({ length: i % 4 }, (_, line) => `A kept line ${line + 1} of a long conversation.`)].join('\n\n')

/**
 * Writes `turns` exchanges more to every coordinator's and task's thread, in the store of an app that is closed, and says
 * how many items each kind of thread has then. The thread's person must have said something to the coordinator.
 */
export const seedTurns = (home: string, turns: number) => {
  const store = new DatabaseSync(join(home, 'profile', 'althar.sqlite'))
  try {
    // The person's own message to the coordinator, whose author and state the seeded ones take.
    const said = store.prepare('SELECT author_actor_id AS author, disposition, state FROM user_inputs LIMIT 1').get()!
    const threads = store.prepare(`SELECT id, project_id, kind FROM threads WHERE kind IN ('coordinator', 'task')`).all()
    const input = store.prepare(
      'INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, disposition, body, author_actor_id, state, accepted_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
    )
    const item = store.prepare(
      'INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, user_input_id, content, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)',
    )
    const at = new Date().toISOString()
    const items: Record<string, number> = {}
    for (const { id, project_id, kind } of threads) {
      const [thread, project] = [String(id), String(project_id)]
      let next = Number(store.prepare('SELECT coalesce(max(sequence), 0) AS n FROM thread_items WHERE thread_id = ?').get(thread)?.n)
      let asked = Number(store.prepare('SELECT coalesce(max(sequence), 0) AS n FROM user_inputs WHERE thread_id = ?').get(thread)?.n)
      for (let i = 1; i <= turns; i++) {
        const inputId = `input_${hex()}`
        const body = `Question ${i}`
        input.run(
          inputId,
          project,
          thread,
          ++asked,
          `cmd_${hex()}`,
          String(said.disposition),
          body,
          String(said.author),
          String(said.state),
          at,
        )
        item.run(`item_${hex()}`, project, thread, ++next, 'user_message', inputId, JSON.stringify({ text: body }), at)
        item.run(`item_${hex()}`, project, thread, ++next, 'agent_message', null, JSON.stringify({ text: reply(i) }), at)
      }
      items[String(kind)] = Number(store.prepare('SELECT count(*) AS n FROM thread_items WHERE thread_id = ?').get(thread)?.n)
    }
    // How many items each thread has, so how many pages it reads back to its beginning.
    return items
  } finally {
    store.close()
  }
}
