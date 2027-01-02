import { Ids, newId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Coordinator } from '../../src/coordinator/coordinator'
import { Instance } from '../../src/store/instance/instance'
import { Plans } from '../../src/workflow/plans/plans'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import * as Runtime from '../../src/runtime'
import type { ToolAccess } from '../../src/agents/tools/toolServer'
import { timestamp } from '../../src/store/records/records'
import { callTool, repository, runtime } from '../support/support'

/*
 * start_task and start_artifact propose a plan and start it, in two writes. Cut off between them, or its run not made, the
 * plan stands held by nobody: called again, the tool starts it, but not one the person held or changed meanwhile.
 */

const LEAD = { agent: 'codex' }

const TOOLS = [
  { tool: 'start_task', asked: { title: 'Look it over', description: 'Look. [lead:wait]', lead: LEAD }, called: 'look-it-over' },
  { tool: 'start_artifact', asked: { title: 'Statuses', request: 'Draw them. [lead:wait]', lead: LEAD }, called: 'Statuses' },
] as const

/** How it was cut off: before the plan was accepted, as where Althar stopped then, or after, its run not made. */
const CUTS = [
  { how: 'before its plan was accepted', refused: 'UPDATE ON task_plans' },
  { how: 'as its run was made', refused: 'INSERT ON runs' },
] as const

const opened = Effect.gen(function* () {
  const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  const threadId = yield* (yield* Coordinator).thread(project.projectId)
  const sessionId = yield* newId(Ids.providerSession)
  const session = { id: sessionId, projectId: project.projectId, threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp }
  const sql = yield* SqlClient.SqlClient
  yield* sql`INSERT INTO provider_sessions ${sql.insert(session)}`
  return { role: 'coordinator', projectId: project.projectId, threadId, sessionId, taskId: null } satisfies ToolAccess
})

/** Calls the tool with the store turning down such a write, which is taken again after. */
const cutOff = (access: ToolAccess, { tool, asked }: (typeof TOOLS)[number], refused: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql.unsafe(`CREATE TRIGGER cut BEFORE ${refused} BEGIN SELECT RAISE(ABORT, 'cut off'); END`)
    assert.include(yield* callTool(access, tool, asked), 'Althar could not do that')
    yield* sql`DROP TRIGGER cut`
    return (yield* plans)[0]?.id ?? ''
  })

const plans = Effect.flatMap(
  SqlClient.SqlClient,
  (sql) => sql<{ id: string; state: string; runs: number }>`
    SELECT p.id, p.state, (SELECT count(*) FROM runs r WHERE r.plan_id = p.id) AS runs FROM task_plans p ORDER BY p.rowid`,
)

const standing = Effect.map(plans, (all) => all.map(({ state, runs }) => [state, runs]))

const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { countdown: Duration.minutes(10) })))

describe('a tool that starts at once, cut off before it did', () => {
  for (const one of TOOLS)
    for (const { how, refused } of CUTS) {
      it.live(`starts it as ${one.tool} is called again, cut off ${how}`, () =>
        Effect.gen(function* () {
          const coordinator = yield* opened
          yield* cutOff(coordinator, one, refused)
          assert.deepStrictEqual(yield* standing, [['proposed', 0]])
          assert.include(yield* callTool(coordinator, one.tool, one.asked), 'Started ')
          // The one plan, not another beside it; and once started, it is started.
          assert.deepStrictEqual(yield* standing, [['accepted', 1]])
          assert.notInclude(yield* callTool(coordinator, one.tool, one.asked), 'Started ')
          assert.deepStrictEqual(yield* standing, [['accepted', 1]])
        }).pipe(Effect.provide(withQueries())),
      )

      it.live(`leaves it to the person who held it since, called again as ${one.tool}, cut off ${how}`, () =>
        Effect.gen(function* () {
          const coordinator = yield* opened
          const planId = yield* cutOff(coordinator, one, refused)
          assert.isTrue(yield* (yield* Plans).hold(planId, (yield* Instance).personId))
          assert.isFalse(yield* (yield* Plans).hold(planId, (yield* Instance).personId))
          assert.include(
            yield* callTool(coordinator, one.tool, one.asked),
            `${one.called} is planned already, so nothing changed: it is held`,
          )
          assert.deepStrictEqual(yield* standing, [['proposed', 0]])
        }).pipe(Effect.provide(withQueries())),
      )

      it.live(`leaves it to the person who changed it since, called again as ${one.tool}, cut off ${how}`, () =>
        Effect.gen(function* () {
          const coordinator = yield* opened
          const planId = yield* cutOff(coordinator, one, refused)
          const steps = [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }] as const
          yield* (yield* Plans).change(planId, steps, (yield* Instance).personId)
          assert.include(yield* callTool(coordinator, one.tool, one.asked), `${one.called} is planned already, so nothing changed`)
          assert.deepStrictEqual(yield* standing, [['proposed', 0]])
        }).pipe(Effect.provide(withQueries())),
      )
    }

  it.live('starts it in other words, and as the person holds its draft leaves it to them', () =>
    Effect.gen(function* () {
      const coordinator = yield* opened
      const [quick] = TOOLS
      yield* cutOff(coordinator, quick, CUTS[1].refused)
      assert.include(yield* callTool(coordinator, 'start_task', { ...quick.asked, description: 'Look at all. [lead:wait]' }), 'Started ')
      assert.deepStrictEqual(yield* standing, [
        ['replaced', 0],
        ['accepted', 1],
      ])
      const other = { ...quick, asked: { ...quick.asked, title: 'Name the months' } } as unknown as typeof quick
      yield* cutOff(coordinator, other, CUTS[1].refused)
      const [draft] = yield* (yield* SqlClient.SqlClient)<{ id: string }>`SELECT id FROM tasks WHERE title = 'Name the months'`
      yield* (yield* Coordinator).holdDraft(coordinator.threadId, `task:${draft?.id}`, (yield* Instance).personId, draft?.id)
      assert.include(yield* callTool(coordinator, 'start_task', other.asked), 'it is held')
      assert.deepStrictEqual((yield* standing).at(-1), ['proposed', 0])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('counts down as propose_plan plans it anew, as nobody holds it', () =>
    Effect.gen(function* () {
      const coordinator = yield* opened
      yield* cutOff(coordinator, TOOLS[0], CUTS[1].refused)
      const said = yield* callTool(coordinator, 'propose_plan', { task: 'look-it-over', lead: LEAD, review: null })
      assert.include(said, 'It starts in 25 seconds')
      const counting =
        yield* (yield* SqlClient.SqlClient)`SELECT 1 AS one FROM task_plans WHERE state = 'proposed' AND starts_at IS NOT NULL`
      assert.lengthOf(counting, 1)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('shows an artifact that started in the thread that started it, called again as its item was cut off, once', () =>
    Effect.gen(function* () {
      const coordinator = yield* opened
      const { tool, asked } = TOOLS[1]
      const sql = yield* SqlClient.SqlClient
      const shown = Effect.map(sql`SELECT id FROM thread_items WHERE kind = 'artifact'`, (items) => items.length)
      yield* sql.unsafe(`CREATE TRIGGER cut BEFORE INSERT ON thread_items WHEN NEW.kind = 'artifact'
        BEGIN SELECT RAISE(ABORT, 'cut off'); END`)
      assert.include(yield* callTool(coordinator, tool, asked), 'Althar could not do that')
      yield* sql`DROP TRIGGER cut`
      assert.deepStrictEqual([yield* standing, yield* shown], [[['accepted', 1]], 0])
      assert.include(yield* callTool(coordinator, tool, asked), 'is being drawn already')
      assert.strictEqual(yield* shown, 1)
      yield* callTool(coordinator, tool, asked)
      assert.strictEqual(yield* shown, 1)
    }).pipe(Effect.provide(withQueries())),
  )
})
