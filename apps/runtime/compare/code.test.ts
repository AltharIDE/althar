import type { FileSide } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { both, same } from './compare'
import { keepAll } from './kept'
import { busy } from './seeds'
import { NAMED, workOn } from './worked'

/*
 * What a thread's code screen reads of its folders, held to what the TypeScript reads of the same ones: both look at the
 * same worktrees and repositories on the disk, each over its own copy of the store.
 */

/** Which bytes a piece from the disk was of: each runtime's own word for them, given back to it alone. */
const withoutVersion = (answer: unknown) => {
  const { answered } = answer as { answered?: Record<string, unknown> }
  return answered === undefined ? answer : { answered: { ...answered, version: typeof answered.version } }
}

describe('a thread’s code', () => {
  it.live('is read as the TypeScript reads it', () =>
    Effect.gen(function* () {
      const store = yield* busy({ items: 0, turns: 0, old: 0 })
      const kept = keepAll(store)
      const worked = workOn(store)
      const runtimes = yield* both(store)
      const { coordinator, tasks } = store
      const all = [...tasks, { taskId: 'task_gone', threadId: 'thr_gone' }]

      for (const { taskId } of all) {
        for (const path of [...NAMED, 'more/README.md', 'more/new.ts', 'elsewhere/README.md'])
          for (const untouched of [undefined, true])
            yield* same(runtimes, 'GetFileDiff', (client) =>
              client.GetFileDiff({ taskId, path, ...(untouched === undefined ? {} : { untouched }) }),
            )
        for (const review of [undefined, ...worked.reports, 'item_gone'])
          yield* same(runtimes, 'GetTaskFindings', (client) =>
            client.GetTaskFindings({ taskId, ...(review === undefined ? {} : { review }) }),
          )
      }
      for (const { taskId } of all) yield* same(runtimes, 'GetLineComments', (client) => client.GetLineComments({ taskId }))
      const sent = (yield* runtimes.rs.GetLineComments({ taskId: tasks[0]?.taskId ?? '' })).comments
      assert.isAbove(sent.filter(({ addressed }) => addressed).length, 0)
      assert.isAbove(sent.filter(({ addressed, at }) => !addressed && at === null).length, 0)
      for (const threadId of [...all.map((task) => task.threadId), coordinator])
        yield* same(runtimes, 'GetSearchFiles', (client) => client.GetSearchFiles({ threadId }))

      const { answered: found } = yield* same(runtimes, 'GetTaskFindings', (client) =>
        client.GetTaskFindings({ taskId: tasks[0]?.taskId ?? '', review: worked.reports[0] ?? '' }),
      )
      assert.isAbove(found?.findings.filter(({ at }) => at?.changed === true).length ?? 0, 0)
      assert.isAbove(found?.findings.filter(({ commit }) => commit !== undefined).length ?? 0, 0)

      const names = [
        ...NAMED,
        'long.ts',
        'src/long.ts:21',
        'src/long.ts#L3-L5',
        'line21',
        'fresh()',
        'more/new.ts',
        `${worked.path}/src/long.ts:4`,
      ]
      for (const threadId of [...all.map((task) => task.threadId), coordinator]) {
        const messages = [{ names }, ...[...worked.said, 'item_gone'].map((itemId) => ({ itemId, names: ['README.md', 'README.md:1'] }))]
        yield* same(runtimes, 'FindCode', (client) => client.FindCode({ threadId, messages }))
        yield* same(runtimes, 'FindCode', (client) => client.FindCode({ threadId, messages: [] }))
        for (const path of [...NAMED, 'more/README.md', `${worked.path}/README.md`]) {
          yield* same(runtimes, 'ReadCode', (client) => client.ReadCode({ threadId, path }))
          yield* same(runtimes, 'ReadCode', (client) => client.ReadCode({ threadId, path, line: 2 }))
          yield* same(runtimes, 'ReadCode', (client) => client.ReadCode({ threadId, path, image: true }))
        }
        for (const commit of [worked.snapshot, '0'.repeat(40), '--all'])
          yield* same(runtimes, 'ReadCode', (client) => client.ReadCode({ threadId, path: 'README.md', commit }))

        const sides: ReadonlyArray<FileSide | undefined> = [undefined, 'before', 'sent']
        for (const side of sides)
          for (const path of [
            ...NAMED,
            'more/README.md',
            `${worked.path}/src/long.ts`,
            ...[1, 2, 3, 4].map((at) => `${worked.input}:${at}`),
          ])
            for (const [offset, length] of [
              [0, 2 * 1024 * 1024],
              [3, 5],
              [1e9, 10],
            ] as const)
              yield* same(
                runtimes,
                'ReadFilePiece',
                (client) => client.ReadFilePiece({ threadId, path, offset, length, ...(side === undefined ? {} : { side }) }),
                withoutVersion,
              )
      }
      for (const canvasId of [...kept.canvases, 'cnv_gone'])
        for (const number of [1, 2, 99])
          yield* same(
            runtimes,
            'ReadCanvasPiece',
            (client) => client.ReadCanvasPiece({ canvasId, number, offset: 0, length: 64 }),
            withoutVersion,
          )
      for (const call of [
        'GetFileDiff',
        'GetTaskFindings',
        'GetLineComments',
        'GetSearchFiles',
        'FindCode',
        'ReadCode',
        'ReadFilePiece',
        'ReadCanvasPiece',
      ])
        assert.isAbove(runtimes.compared.get(call) ?? 0, 0, call)
      process.stderr.write(`Compared: ${[...runtimes.compared].map(([call, count]) => `${call} ${count}`).join(', ')}\n`)
    }).pipe(Effect.scoped),
  )
})
