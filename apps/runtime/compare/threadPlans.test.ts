import { DatabaseSync } from 'node:sqlite'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { type PlanStep, scansOf } from '../../../packages/runtime/tests/support/plans'
import { cargoBuilt, clientOver, profileOf, started } from './compare'
import { busy } from './seeds'

/*
 * That each query the Rust runs as a thread opens finds its rows by an index, held as the TypeScript's are
 * (packages/runtime/tests/read/queries/threadPlans.test.ts). The runtime is one built with the harness's hold on it, which
 * says the statements its screens' reader ran (apps/runtime/crates/record/src/heard.rs).
 */

describe('opening a thread', () => {
  it.live('finds every row it reads by an index, in a task with a run and a long thread, and in the coordinator', () =>
    Effect.gen(function* () {
      const { database, worktreeRoot, tasks, projects, coordinator } = yield* busy({ items: 150, turns: 4, old: 2 })
      // Cleared at its second item: what is open before it is looked for too.
      const cleared = new DatabaseSync(database)
      cleared.prepare('UPDATE threads SET view_from = 2 WHERE id = ?').run(coordinator)
      cleared.close()
      const profile = profileOf(database)
      const control = { ALTHAR_TEST_CONTROL: JSON.stringify({ clock: new Date().toISOString(), ids: 'plans' }) }
      const built = cargoBuilt('althar-runtime', '-p', 'althar-runtime', '--features', 'althar-runtime/testing')
      const runtime = yield* Effect.acquireRelease(
        Effect.sync(() => started(profile, worktreeRoot, control, [built])),
        (one) =>
          Effect.promise(async () => {
            one.post({ type: 'shutdown' })
            assert.strictEqual(await one.exited, 0, one.log())
          }),
      )
      yield* Effect.promise(() => runtime.message('runtime-ready'))
      // Whether the coordinator's agent is signed in is asked once the window shows its first screen.
      runtime.post({ type: 'first-screen' })
      const client = yield* clientOver(runtime.open())
      let asked = 0
      /** The statements read since last asked. */
      const statements = Effect.promise(async () => {
        const requestId = `${(asked += 1)}`
        runtime.post({ type: 'test', requestId, do: 'statements' })
        for (;;) {
          const answer = runtime.said.find((one) => one.type === 'tested' && one.requestId === requestId)
          if (answer !== undefined) {
            assert.isUndefined(answer.error)
            return JSON.parse(String(answer.value)) as ReadonlyArray<string>
          }
          await new Promise((resolve) => setTimeout(resolve, 5))
        }
      })
      yield* statements
      const reads = new Map<string, number>()
      const [[long], [projectId]] = [tasks, projects]
      if (long === undefined || projectId === undefined) return assert.fail('no task')
      const threads = [
        client.GetThread({ threadId: long.threadId, limit: 0 }),
        client.GetThread({ threadId: long.threadId }),
        client.GetThread({ threadId: long.threadId, limit: 40, before: 100 }),
        client.GetCoordinator({ projectId }),
      ]
      for (const read of threads) {
        yield* read
        const times = new Map<string, number>()
        for (const text of yield* statements) if (/^\s*(SELECT|WITH)\b/i.test(text)) times.set(text, (times.get(text) ?? 0) + 1)
        // The store is read again with what git answered of it, whole: how often a statement ran is of one such reading.
        const readings =
          [...times].find(([text]) => text.includes('conversation_version') || text.includes('SELECT project_id, view_from'))?.[1] ??
          assert.fail('no reading')
        for (const [text, count] of times) reads.set(text, Math.max(reads.get(text) ?? 0, Math.ceil(count / readings)))
      }
      // The parts of the read that only a task with a run, and a page with earlier items, reach.
      const texts = [...reads.keys()].join('\n')
      assert.include(texts, 'turn_deliveries')
      assert.include(texts, 'execution_graph_revisions')
      assert.match(texts, /i\.sequence <= \?/)
      assert.match(texts, /i\.sequence < \?\d+\s[^;]*AND \(\s*\(i\.kind = 'task'/)

      const store = new DatabaseSync(database, { readOnly: true })
      const scans = []
      for (const [text, times] of reads) {
        const found = scansOf(text, store.prepare(`EXPLAIN QUERY PLAN ${text}`).all() as unknown as ReadonlyArray<PlanStep>, times)
        if (found.length > 0) scans.push({ scans: found, times, query: text.replace(/\s+/g, ' ').slice(0, 300) })
      }
      store.close()
      assert.deepStrictEqual(scans, [])
    }).pipe(Effect.scoped),
  )
})
