import { DatabaseSync } from 'node:sqlite'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { growingScansOf, type PlanStep, scansOf } from '../../../packages/runtime/tests/support/plans'
import { cargoBuilt, clientOver, profileOf, started } from './compare'
import { busy } from './seeds'

/*
 * That each query the Rust runs as a thread opens finds its rows by an index, and that none it runs as Home opens reads a
 * table that grows with every agent's turn whole, held as the TypeScript's are
 * (packages/runtime/tests/read/queries/threadPlans.test.ts, packages/runtime/tests/api/homeScans.test.ts). The runtime is one
 * built with the harness's hold on it, which says the statements its readers ran (apps/runtime/crates/record/src/heard.rs).
 */

/** The Rust on a store, past its first screen: a window's client, and the statements its readers ran since last asked. */
const listened = (database: string, worktreeRoot: string) =>
  Effect.gen(function* () {
    const control = { ALTHAR_TEST_CONTROL: JSON.stringify({ clock: new Date().toISOString(), ids: 'plans' }) }
    const built = cargoBuilt('althar-runtime', '-p', 'althar-runtime', '--features', 'althar-runtime/testing')
    const runtime = yield* Effect.acquireRelease(
      Effect.sync(() => started(profileOf(database), worktreeRoot, control, [built])),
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
    /** Each read since last asked, with its lane: only those that read, as often as they ran. */
    const reads = Effect.promise(async () => {
      const requestId = `${(asked += 1)}`
      runtime.post({ type: 'test', requestId, do: 'statements' })
      for (;;) {
        const answer = runtime.said.find((one) => one.type === 'tested' && one.requestId === requestId)
        if (answer !== undefined) {
          assert.isUndefined(answer.error)
          const ran = JSON.parse(String(answer.value)) as ReadonlyArray<readonly [lane: string, text: string]>
          return ran.filter(([, text]) => /^\s*(SELECT|WITH)\b/i.test(text))
        }
        await new Promise((resolve) => setTimeout(resolve, 5))
      }
    })
    yield* reads
    return { client, reads }
  })

const planned = (store: DatabaseSync, text: string) =>
  store.prepare(`EXPLAIN QUERY PLAN ${text}`).all() as unknown as ReadonlyArray<PlanStep>

describe('opening a thread', () => {
  it.live('finds every row it reads by an index, in a task with a run and a long thread, and in the coordinator', () =>
    Effect.gen(function* () {
      const { database, worktreeRoot, tasks, projects, coordinator } = yield* busy({ items: 150, turns: 4, old: 2 })
      // Cleared at its second item: what is open before it is looked for too.
      const cleared = new DatabaseSync(database)
      cleared.prepare('UPDATE threads SET view_from = 2 WHERE id = ?').run(coordinator)
      cleared.close()
      const { client, reads: ran } = yield* listened(database, worktreeRoot)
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
        for (const [lane, text] of yield* ran) if (lane === 'interactive') times.set(text, (times.get(text) ?? 0) + 1)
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
        const found = scansOf(text, planned(store, text), times)
        if (found.length > 0) scans.push({ scans: found, times, query: text.replace(/\s+/g, ' ').slice(0, 300) })
      }
      store.close()
      assert.deepStrictEqual(scans, [])
    }).pipe(Effect.scoped),
  )
})

describe('opening Home', () => {
  it.live('reads no table that grows with every agent’s turn whole, in either of its lanes', () =>
    Effect.gen(function* () {
      const { database, worktreeRoot, tasks, projects } = yield* busy({ items: 150, turns: 4, old: 2 })
      const { client, reads: ran } = yield* listened(database, worktreeRoot)
      const [[task], [projectId]] = [tasks, projects]
      if (task === undefined || projectId === undefined) return assert.fail('no task')
      // As the window opens on Home: what it shows, and what it reads ahead for each project's tab and its composer.
      yield* Effect.all(
        [
          client.ListProjects(),
          client.GetHome({}),
          client.GetProjectRules({ projectId }),
          client.GetProjectPulse({ projectId }),
          client.ListPresets({}),
          client.ListPresets({ projectId }),
          client.Status({}),
          client.GetStorageSize({ place: 'profile', refresh: true }),
          client.GetLoad({}),
          client.GetWorkers({}),
          client.ListAgentCommands({ threadId: task.threadId, agentId: 'claude-code' }),
        ],
        { concurrency: 'unbounded' },
      )
      const texts = new Set((yield* ran).map(([, text]) => text))
      assert.isAbove(texts.size, 10)
      const store = new DatabaseSync(database, { readOnly: true })
      const scans = [...texts].flatMap((text) =>
        growingScansOf(text, planned(store, text)).map((scan) => `${scan}: ${text.replace(/\s+/g, ' ').slice(0, 300)}`),
      )
      store.close()
      assert.deepStrictEqual(scans, [])
    }).pipe(Effect.scoped),
  )
})
