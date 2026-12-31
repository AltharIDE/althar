import { DatabaseSync } from 'node:sqlite'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { answer, both, but, type Both, type Client } from './compare'
import { type Busy, busy } from './seeds'
import { workOn } from './worked'

/*
 * Each task's card worked out from its task alone, held to the TypeScript's of the same task: with none written, and with
 * how far they are written behind the record, as a profile closed soon after a change leaves it. No read is refused for
 * either, and what the reads say comes to what the TypeScript says, once git was asked.
 */

/** Changes the store the Rust opens, before it does. */
const changing = (sql: string) => (database: string) => {
  const store = new DatabaseSync(database, { timeout: 5_000 })
  store.exec(sql)
  store.close()
}

/** Leaves a closed store's tasks each standing otherwise: one asking the person, one failed, one with red checks, one waiting for another. */
const standing = ({ database, projects, tasks }: Busy) => {
  const store = new DatabaseSync(database, { timeout: 5_000 })
  const [asks, failed, red, waits] = tasks.map(({ taskId }) => taskId)
  if (asks === undefined || failed === undefined || red === undefined || waits === undefined) return assert.fail('four tasks')
  const at = '2026-10-02T08:00:00.000Z'
  store
    .prepare(
      `INSERT INTO attention_requests (id, project_id, task_id, kind, addressee_actor_id, payload, state, created_at)
       SELECT 'attn_' || lower(hex(randomblob(16))), ?, ?, 'question', (SELECT id FROM actors WHERE kind = 'person'), ?, 'open', ?`,
    )
    .run(projects[0] ?? '', asks, JSON.stringify({ questions: [{ question: 'Which one?', options: [] }] }), at)
  const attempt = `SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
    JOIN runs r ON r.id = e.run_id WHERE r.task_id = ? ORDER BY a.rowid DESC LIMIT 1`
  store.prepare(`UPDATE node_attempts SET state = 'failed', error_class = 'agent', output = NULL WHERE id = (${attempt})`).run(failed)
  store.prepare(`UPDATE runs SET state = 'failed', end_reason = 'It broke.' WHERE task_id = ?`).run(failed)
  store
    .prepare(
      `UPDATE external_links SET snapshot = json_set(snapshot, '$.checks',
        json('{"outcome":"failing","passed":1,"failed":1,"running":0,"total":2,"failing":["test"],"list":[{"name":"lint","state":"passed"},{"name":"test","state":"failed"}]}'))
       WHERE task_id = ? AND kind = 'change'`,
    )
    .run(red)
  store.prepare(`INSERT INTO task_waits (task_id, on_task_id, created_at) VALUES (?, ?, ?)`).run(waits, asks, at)
  // One that settled, and was shipped again after: that run came to nothing, and the task's time is still the one before's.
  const again = store.prepare(`SELECT id FROM tasks WHERE state = 'done' AND slug = 'old-task-1'`).get() as { id: string } | undefined
  if (again === undefined) return assert.fail('a settled task')
  for (const [n, state, begun] of [
    [1, 'succeeded', '2026-10-01T08:00:00.000Z'],
    [2, 'cancelled', '2026-10-01T10:00:00.000Z'],
  ] as const) {
    const [run, one] = [`run_${String(n).padStart(32, '0')}`, `ratt_${String(n).padStart(32, '0')}`]
    store
      .prepare(
        `INSERT INTO runs (id, project_id, task_id, workflow_version_id, policy_id, state, created_at)
         SELECT ?, project_id, ?, workflow_version_id, policy_id, ?, ? FROM runs WHERE task_id = ? LIMIT 1`,
      )
      .run(run, again.id, state, begun, asks)
    store
      .prepare(
        `INSERT INTO run_attempts (id, project_id, run_id, attempt_number, device_id, controller_instance_id, state, started_at)
         SELECT ?, r.project_id, r.id, 1, a.device_id, a.controller_instance_id, a.state, ? FROM runs r, run_attempts a WHERE r.id = ? LIMIT 1`,
      )
      .run(one, begun, run)
  }
  store.close()
}

/** What each screen of cards says, with where the record stands put aside, which each runtime moves as it says a card. */
const plainly = (said: unknown) =>
  JSON.parse(JSON.stringify(said), (key, value: unknown) =>
    ['cursor', 'at', 'positions', 'since'].includes(key) && value !== null && typeof value !== 'string'
      ? 'here'
      : key === 'since' && typeof value === 'string'
        ? 'then'
        : value,
  ) as unknown

type Ask = readonly [string, (client: Client) => Effect.Effect<unknown, unknown>]

const asks = ({ projects, tasks, coordinator }: Busy): ReadonlyArray<Ask> => [
  ['ListProjects', (client) => client.ListProjects()],
  ['GetHome', (client) => client.GetHome({})],
  ...projects.flatMap((projectId): ReadonlyArray<Ask> => [
    [`GetBoard ${projectId}`, (client) => client.GetBoard({ projectId })],
    [`GetOlderSettled ${projectId}`, (client) => client.GetOlderSettled({ projectId, before: '9999-01-01T00:00:00.000Z', taskId: '' })],
    [
      `GetCollections ${projectId}`,
      (client) =>
        client.GetCollections({
          collections: [{ key: { of: 'projects' } }, { key: { of: 'open', projectId } }, { key: { of: 'settled', projectId } }],
        }),
    ],
  ]),
  ...[coordinator, ...tasks.map(({ threadId }) => threadId)].map((threadId): Ask => [
    `items ${threadId}`,
    (client) => client.GetCollections({ collections: [{ key: { of: 'items', threadId } }] }),
  ]),
]

/** Every screen of cards, asked at once and never refused, then until the Rust says what the TypeScript does. */
const comeToTheSame = (runtimes: Both, store: Busy) =>
  Effect.gen(function* () {
    for (const [call, ask] of asks(store)) assert.notProperty((yield* answer(ask(runtimes.rs))) as object, 'refused', call)
    for (const [call, ask] of asks(store)) {
      const until = Date.now() + 20_000
      for (;;) {
        const ts = plainly(yield* answer(ask(runtimes.ts)))
        const rs = plainly(yield* answer(ask(runtimes.rs)))
        const right = but(ts, rs)
        if (JSON.stringify(inOrder(rs)) === JSON.stringify(inOrder(right)) || Date.now() > until) {
          assert.deepStrictEqual(rs, right, call)
          break
        }
        yield* Effect.sleep('250 millis')
      }
    }
  })

/** With its keys in one order, to be told from another by its text. */
const inOrder = (value: unknown): unknown =>
  Array.isArray(value)
    ? value.map(inOrder)
    : typeof value === 'object' && value !== null
      ? Object.fromEntries(
          Object.entries(value)
            .sort(([a], [b]) => (a < b ? -1 : 1))
            .map(([key, one]) => [key, inOrder(one)]),
        )
      : value

describe('a store whose cards are written behind its record', () => {
  it.live('is read, never refused, and comes to what the TypeScript says', () =>
    Effect.gen(function* () {
      const store = yield* busy({ items: 0, turns: 0, old: 4 })
      const runtimes = yield* both(
        store,
        changing(`INSERT OR REPLACE INTO board_cards_as_of (one, cursor) SELECT 1, max(0, max(cursor) - 6) FROM change_log`),
      )
      yield* comeToTheSame(runtimes, store)
    }).pipe(Effect.scoped),
  )

  it.live('and one with no card written at all', () =>
    Effect.gen(function* () {
      const store = yield* busy({ items: 0, turns: 0, old: 4 })
      workOn(store)
      standing(store)
      const runtimes = yield* both(store, changing('DELETE FROM board_card_views; UPDATE board_cards_as_of SET cursor = 0'))
      const shown = yield* Effect.forEach(store.projects, (projectId) => runtimes.ts.GetBoard({ projectId }))
      const phases = new Set(shown.flatMap(({ tasks }) => tasks.map(({ phase }) => phase)))
      assert.includeMembers([...phases], ['ready', 'settled', 'stopped', 'waiting'])
      const shipped = shown.flatMap(({ tasks }) => tasks).find(({ slug }) => slug === 'old-task-1')
      assert.strictEqual(shipped?.startedAt, '2026-10-01T08:00:00.000Z')
      yield* comeToTheSame(runtimes, store)
    }).pipe(Effect.scoped),
  )
})
