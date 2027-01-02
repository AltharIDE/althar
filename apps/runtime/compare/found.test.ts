import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import type { FinderQuery } from '@althar/contracts'
import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { both, type Both, same } from './compare'
import { keepAll } from './kept'
import { oddItems } from './odd'
import { busy } from './seeds'

/*
 * What search finds, held to what the TypeScript finds in the same store: the whole catalogue a page at a time, and what
 * is typed looked for in the index, which each runtime fills for itself.
 */

/** Whether a runtime's index has all its store holds. */
const isFilled = (database: string) => {
  const store = new DatabaseSync(database, { readOnly: true })
  const { waiting, filled } = store
    .prepare('SELECT (SELECT count(*) FROM finder_dirty) AS waiting, (SELECT count(*) FROM finder_progress WHERE done = 1) AS filled')
    .get() as { waiting: number; filled: number }
  store.close()
  return waiting === 0 && filled === 5
}

const filled = ({ database, profile }: Both) =>
  until(
    Effect.sync(() => isFilled(database) && isFilled(join(profile, 'althar.sqlite'))),
    (both) => both,
    'both indexes filled',
  )

/** What people type: words, their endings, initials, what the index has a syntax for, and what is in nothing. */
const TYPED = [
  '',
  '  ',
  '--',
  'a',
  'the',
  'tasks',
  'fixing',
  'ADDED',
  'àdd',
  'task 1',
  'a"b',
  'NEAR(x) OR *',
  'mrd',
  'tk nn',
  '100%_',
  'one two three four five six seven eight nine ten eleven twelve thirteen',
  'zzzzqq',
]

describe('what search finds', () => {
  it.live('is what the TypeScript finds', () =>
    Effect.gen(function* () {
      const store = yield* busy({ items: 700, turns: 12, old: 8 })
      keepAll(store)
      oddItems(store.database, store.coordinator, 60)
      const runtimes = yield* both(store)
      yield* filled(runtimes)

      const kinds = new Set<string>()
      let [after, pages]: [string | null, number] = ['', 0]
      while (after !== null) {
        const from: string = after
        const { answered } = yield* same(runtimes, 'GetSearchDocuments', (client) =>
          client.GetSearchDocuments(from === '' ? {} : { after: from }),
        )
        for (const { kind } of answered?.documents ?? []) kinds.add(kind)
        after = answered?.next ?? null
        pages += 1
      }
      assert.isAbove(pages, 2)
      for (const kind of ['conversation', 'pull', 'note', 'said', 'task']) assert.isTrue(kinds.has(kind), kind)
      for (const from of ['conversation:~', 'link:', 'note:~', 'said:item_8', 'said:~', 'task:task_8', 'zebra'])
        yield* same(runtimes, 'GetSearchDocuments', (client) => client.GetSearchDocuments({ after: from }))

      const [projectId = ''] = store.projects
      const asked: ReadonlyArray<Omit<FinderQuery, 'text'>> = [
        {},
        { projectId },
        { projectId: 'project_gone' },
        { matchAny: true },
        { kinds: [] },
        { kinds: ['said'] },
        { kinds: ['task', 'pull', 'issue', 'conversation', 'said', 'note'], projectId },
      ]
      let hits = 0
      for (const text of TYPED)
        for (const more of asked) {
          const { answered } = yield* same(runtimes, 'GetSearchDocuments', (client) =>
            client.GetSearchDocuments({ search: { text, ...more } }),
          )
          hits += answered?.documents.length ?? 0
        }
      assert.isAbove(hits, 100)
    }).pipe(Effect.scoped),
  )
})
