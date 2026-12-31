import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { ThreadSnapshot } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { both, same } from './compare'
import { oddItems } from './odd'
import { busy } from './seeds'
import { vary } from './varied'
import { ways } from './ways'

/*
 * A task's thread as its screen opens on it, held to the TypeScript's of the same store: tasks standing in every way its
 * head says something of, and threads of items every release may have kept, whole or not. And a project's coordinator, its
 * view whole or cleared.
 */

/** What a thread's head may say, by the contract. */
const HEAD = Object.keys(ThreadSnapshot.fields.task.fields)

/** Where the record stands, which each runtime moves as it says a card; and the agents by name, where the TypeScript here has fakes. */
const plainly = (answer: unknown) =>
  JSON.parse(JSON.stringify(answer), (key, value: unknown) =>
    key === 'cursor' || key === 'positions' ? 'here' : key === 'agentName' ? 'its agent' : value,
  ) as unknown

/** The same of a coordinator's, but for whether the agent it suggests can start: the TypeScript here has fakes of them. */
const opening = (answer: unknown) =>
  JSON.parse(JSON.stringify(plainly(answer)), (key, value: unknown) =>
    key === 'suggested' && value !== null ? { ...(value as object), available: 'here' } : value,
  ) as unknown

/** Where two answers part, each place with what either says there. */
const parting = (rust: unknown, ts: unknown, at = ''): ReadonlyArray<string> => {
  if (typeof rust !== 'object' || typeof ts !== 'object' || rust === null || ts === null || Array.isArray(rust) !== Array.isArray(ts))
    return Object.is(rust, ts) ? [] : [`${at}: ${JSON.stringify(rust)} where the TypeScript says ${JSON.stringify(ts)}`]
  const [its, of] = [rust as Record<string, unknown>, ts as Record<string, unknown>]
  return [...new Set([...Object.keys(its), ...Object.keys(of)])].flatMap((key) => parting(its[key], of[key], `${at}/${key}`))
}

/** The one row a query of a store finds. */
const rowOf = (database: string, query: string, ...params: ReadonlyArray<string>) => {
  const store = new DatabaseSync(database, { readOnly: true })
  const row = store.prepare(query).get(...params) as { last: number }
  store.close()
  return row
}

/** The tasks of a store no run has begun: what waits for others among them. */
const drafted = (database: string) => {
  const store = new DatabaseSync(database, { readOnly: true })
  const all = store
    .prepare(`SELECT t.id FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.kind = 'task' AND k.state = 'draft' ORDER BY t.id`)
    .all() as Array<{ id: string }>
  store.close()
  return all.map(({ id }) => ({ threadId: id, ways: ['drafted, waiting for another'] }))
}

describe('a thread', () => {
  it.live(
    'opens as the TypeScript opens it, however its task stands',
    () =>
      Effect.gen(function* () {
        const store = yield* busy({ items: 0, turns: 0, old: 1 })
        const varied = vary(store)
        const runtimes = yield* both(store)
        const [made, alike] = [varied(store.database), varied(join(runtimes.profile, 'althar.sqlite'))]
        assert.deepStrictEqual(made, alike)
        assert.lengthOf(made, ways.length * 2)
        const parted: Array<string> = []
        const said = new Set<string>()
        for (const { threadId, ways } of [...made, ...drafted(store.database)]) {
          const read = same(runtimes, 'GetThread', (client) => client.GetThread({ threadId, limit: 20 }), plainly)
          const { answered } = yield* Effect.catchDefect(read, (defect) => {
            const { actual, expected } = defect as { readonly actual?: unknown; readonly expected?: unknown }
            parted.push([ways.join(' + '), ...parting(actual, expected)].join('\n'))
            return Effect.succeed({ answered: undefined })
          })
          if (answered === undefined) continue
          assert.strictEqual(answered.threadId, threadId)
          for (const [key, value] of Object.entries(answered.task ?? {}))
            if (value !== null && value !== undefined && value !== false && !(Array.isArray(value) && value.length === 0)) said.add(key)
        }
        assert.strictEqual(parted.join('\n\n'), '')
        // Every one of a head's facts was said of some task, but those only a runtime at work knows, and what it runs.
        const unsaid = HEAD.filter((key) => !said.has(key))
        assert.sameMembers(unsaid, [
          'checksBack',
          'conflictUnchecked',
          'conflictUnsent',
          'launches',
          'notInWorkspace',
          'notInWorkspaceAwaySince',
        ])
      }).pipe(Effect.scoped),
    300_000,
  )

  it.live('opens on items of every kind any release kept', () =>
    Effect.gen(function* () {
      const store = yield* busy({ items: 0, turns: 0, old: 0 })
      const [, task] = store.tasks
      if (task === undefined) return assert.fail('no task')
      const { threadId } = task
      oddItems(store.database, threadId, 12, 7)
      const runtimes = yield* both(store)
      let before: number | undefined
      for (;;) {
        const page = { threadId, limit: 80, ...(before === undefined ? {} : { before }) }
        const { answered } = yield* same(runtimes, 'GetThread', (client) => client.GetThread(page), plainly)
        const first = answered?.items.find((item) => item.kind !== 'small_change')
        if (answered?.earlier !== true || first === undefined) break
        before = first.sequence
      }
    }).pipe(Effect.scoped),
  )

  it.live('opens a project’s coordinator the same, however its view stands', () =>
    Effect.gen(function* () {
      const store = yield* busy({ items: 0, turns: 0, old: 0 })
      oddItems(store.database, store.coordinator, 3, 11)
      const runtimes = yield* both(store)
      const { last } = rowOf(store.database, 'SELECT max(sequence) AS last FROM thread_items WHERE thread_id = ?', store.coordinator)
      // Whole; cleared at its start, in the middle, near its end and past it; and each again with what came before it open.
      const views = [
        { from: null, open: 0 },
        ...[2, Math.floor(last / 2), last - 5, last + 1].flatMap((from) => [0, 1].map((open) => ({ from, open }))),
      ]
      const seen: Array<{ cleared: boolean; clearable: boolean; carried: boolean }> = []
      for (const { from, open } of views) {
        for (const database of [store.database, join(runtimes.profile, 'althar.sqlite')]) {
          const kept = new DatabaseSync(database, { timeout: 5_000 })
          kept.prepare('UPDATE threads SET view_from = ?, earlier_shown = ? WHERE id = ?').run(from, open, store.coordinator)
          kept.close()
        }
        for (const projectId of store.projects)
          for (const page of [{ limit: 0 }, {}, { limit: 7 }, { limit: 30, before: Math.floor(last / 2) + 10 }]) {
            const { answered } = yield* same(runtimes, 'GetCoordinator', (client) => client.GetCoordinator({ projectId, ...page }), opening)
            if (answered === undefined) return assert.fail('refused')
            const carried = from !== null && open === 0 && answered.items.some((item) => item.sequence < from)
            seen.push({ cleared: answered.view.cleared, clearable: answered.view.clearable, carried })
          }
      }
      for (const way of ['cleared', 'clearable', 'carried'] as const)
        for (const is of [true, false])
          assert.isTrue(
            seen.some((one) => one[way] === is),
            `${way}: ${is}`,
          )
      const { refused } = yield* same(runtimes, 'GetCoordinator', (client) => client.GetCoordinator({ projectId: 'proj_missing' }))
      assert.isDefined(refused)
    }).pipe(Effect.scoped),
  )
})
