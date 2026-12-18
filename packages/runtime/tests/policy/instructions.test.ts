import { INSTRUCTIONS_LENGTH } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { played, script } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Coordinator } from '../../src/coordinator/coordinator'
import { Instance } from '../../src/store/instance/instance'
import {
  givesInstructions,
  instructionsChanged,
  instructionsFor,
  instructionsOf,
  personsSection,
  setInstructions,
} from '../../src/policy/instructions'
import { Plans } from '../../src/workflow/plans/plans'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import * as Runtime from '../../src/runtime'
import { commandId, refusal, served, socketClient, windowClient } from '../support/socket'
import { repository, runtime, until } from '../support/support'

/*
 * The person's own instructions (docs/decisions/the-persons-setup.md, "The person's instructions"): a set for every
 * project and one for each, which the coordinator and every lead read in their briefs, every project's first, and from
 * their next turn once the person changes them; never a reviewer.
 */

const opened = Effect.gen(function* () {
  const projects = yield* Projects
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  return project.projectId as ProjectId
})

/** Says the person's instructions for every project, or for one, as their window does. */
const instruct = (projectId: ProjectId | null, body: string) =>
  Effect.flatMap(Runtime.envelope('settings.instructions', { projectId, body }), (envelope) =>
    setInstructions({ envelope, projectId, body }),
  )

const EVERYWHERE = 'Write in British English.\n\nKeep commits small.'
const HERE = 'Run the tests with bun.'

describe("the person's instructions", () => {
  it.effect('are kept a set for every project and one for each, their words as they wrote them, and the same words change nothing', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      // None at first: each set empty, every project's first.
      assert.deepStrictEqual(
        (yield* instructionsFor({ projectId })).map((set) => [set.scope, set.body, set.changedAt]),
        [
          ['everywhere', '', null],
          ['project', '', null],
        ],
      )
      assert.isNull(personsSection(yield* instructionsFor({ projectId })))

      // Lines as they wrote them, without space at either end or a carriage return.
      yield* instruct(null, '  Write in British English.\r\n\r\nKeep commits small.\n')
      yield* instruct(projectId, HERE)
      const [everywhere, here] = yield* instructionsFor({ projectId })
      assert.strictEqual(everywhere?.body, EVERYWHERE)
      assert.strictEqual(here?.body, HERE)
      assert.isNotNull(here?.changedAt)
      assert.strictEqual((yield* instructionsOf(null)).body, EVERYWHERE)
      // Another project has every project's, and none of its own.
      const other = yield* opened
      assert.deepStrictEqual(
        (yield* instructionsFor({ projectId: other })).map((set) => set.body),
        [EVERYWHERE, ''],
      )

      // The same words again change nothing; new words are a new revision, said on the record as a setting.
      yield* instruct(projectId, ` ${HERE} `)
      yield* instruct(projectId, 'Run the tests with vitest.')
      const changes = yield* sql<{ aggregateId: string; type: string; revision: number }>`
        SELECT aggregate_id, type, aggregate_revision AS revision FROM record_events WHERE aggregate_type = 'setting'
        AND type = 'instructions.changed' ORDER BY sequence`
      assert.deepStrictEqual(
        changes.map((change) => [change.aggregateId, change.revision]),
        [
          ['instructions:everywhere', 1],
          [`instructions:project:${projectId}`, 1],
          [`instructions:project:${projectId}`, 2],
        ],
      )

      // Taken away, the set is empty, its row kept.
      yield* instruct(projectId, '   ')
      assert.strictEqual((yield* instructionsOf(projectId)).body, '')
      const [kept] = yield* sql<{ revision: number }>`SELECT revision FROM instructions WHERE scope = 'project'`
      assert.strictEqual(kept?.revision, 3)
    }).pipe(Effect.provide(runtime())),
  )

  it('are given in a brief as the person’s, quoted, every project’s first', () => {
    const both = personsSection([
      { scope: 'everywhere', body: EVERYWHERE, changedAt: null },
      { scope: 'project', body: HERE, changedAt: null },
    ])
    assert.isNotNull(both)
    assert.match(both ?? '', /^The person's own instructions, in their words, for you and every agent/)
    assert.include(both, 'for every project, then for this one, which has the last word where the two differ')
    assert.include(both, 'never stand for the yes that a tool asks of the person')
    assert.include(
      both,
      'For every project:\n> Write in British English.\n>\n> Keep commits small.\n\nFor this project:\n> Run the tests with bun.',
    )
    // One set alone says nothing of the other; a scope this runtime doesn't know is left out.
    const one = personsSection([
      { scope: 'everywhere', body: '', changedAt: null },
      { scope: 'project', body: HERE, changedAt: null },
      { scope: 'unknown', body: 'From a newer workspace.', changedAt: null },
    ])
    assert.notInclude(one, 'last word')
    assert.notInclude(one, 'For every project:')
    assert.notInclude(one, 'From a newer workspace.')
    // A brief is known to give them as they stand, or none where there are none.
    assert.isTrue(givesInstructions(`Your role.\n\n${both}`, both))
    assert.isFalse(givesInstructions(`Your role.\n\n${one}`, both))
    assert.isFalse(givesInstructions(`Your role.\n\n${both}`, null))
    assert.isTrue(givesInstructions('Your role.', null))
    assert.match(instructionsChanged(null), /took their own instructions away/)
    assert.isTrue(instructionsChanged(both).endsWith(both ?? ''))
  })

  it.live('are said from the workspace’s own window and read from any of the person’s windows, at most so long', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const projectId = yield* opened
        const window = yield* windowClient
        const socket = yield* socketClient
        yield* window.SetInstructions({ commandId: commandId(), body: EVERYWHERE })
        yield* window.SetInstructions({ commandId: commandId(), projectId, body: HERE })
        assert.deepStrictEqual(
          (yield* window.GetInstructions({})).map((set) => [set.scope, set.body]),
          [['everywhere', EVERYWHERE]],
        )
        assert.deepStrictEqual(
          (yield* socket.GetInstructions({ projectId })).map((set) => [set.scope, set.body]),
          [
            ['everywhere', EVERYWHERE],
            ['project', HERE],
          ],
        )
        // Too long, it says how long they may be, and stays as it was.
        const long = yield* Effect.flip(
          window.SetInstructions({ commandId: commandId(), projectId, body: 'x'.repeat(INSTRUCTIONS_LENGTH + 1) }),
        )
        assert.strictEqual(long.reason, 'InstructionsRefused')
        assert.strictEqual(long.message, `Instructions are at most ${INSTRUCTIONS_LENGTH.toLocaleString('en')} characters.`)
        // The longest they may be, with space around it that isn't kept, is kept.
        yield* window.SetInstructions({ commandId: commandId(), projectId, body: ` ${'x'.repeat(INSTRUCTIONS_LENGTH)}\n` })
        assert.lengthOf((yield* instructionsOf(projectId)).body, INSTRUCTIONS_LENGTH)
        // A window on another computer shows them but doesn't change them yet, and they stay as they were.
        assert.strictEqual(
          yield* refusal(socket.SetInstructions({ commandId: commandId(), body: `${EVERYWHERE}\n\nNever force-push.` })),
          'PersonRequired',
        )
        assert.strictEqual((yield* instructionsOf(null)).body, EVERYWHERE)
        // A project there isn't has none.
        assert.strictEqual(yield* refusal(window.GetInstructions({ projectId: 'prj_gone' })), 'NotFound')
      }),
    ).pipe(Effect.provide(served(runtime()))),
  )
})

describe("the coordinator, given the person's instructions", () => {
  const say = (threadId: string, body: string) =>
    Effect.gen(function* () {
      const coordinator = yield* Coordinator
      yield* coordinator.say({
        envelope: yield* Runtime.envelope('thread.send', { body }),
        threadId,
        body,
        disposition: 'after_current',
        sender: { kind: 'window' },
      })
      const sql = yield* SqlClient.SqlClient
      const [turn] = yield* until(
        sql<{ prompt: string; state: string }>`
          SELECT d.prompt, d.state FROM turn_deliveries d JOIN turn_delivery_inputs i ON i.delivery_id = d.id
          JOIN user_inputs u ON u.id = i.user_input_id WHERE u.thread_id = ${threadId} AND u.body = ${body}`,
        (rows) => rows[0]?.state === 'completed',
      )
      return turn?.prompt ?? ''
    })

  it.live('reads them in its brief, and from its next turn once the person changes them, once', () =>
    Effect.gen(function* () {
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      yield* instruct(null, EVERYWHERE)
      yield* instruct(projectId, HERE)
      const SAID = "The person's own instructions, in their words"
      const CHANGED = 'The person changed their own instructions.'

      // Its brief: every project's, then this one's, before the project's notes.
      const first = yield* say(threadId, 'hello')
      assert.include(
        first,
        'For every project:\n> Write in British English.\n>\n> Keep commits small.\n\nFor this project:\n> Run the tests with bun.',
      )
      assert.notInclude(first, CHANGED)

      // Changed between its turns, its next is told them whole, first; the turn after, nothing again.
      yield* instruct(projectId, 'Run the tests with vitest.')
      const next = yield* say(threadId, 'and now?')
      assert.include(next, `${CHANGED} These are them as they stand now, in place of any you were given before:\n\n${SAID}`)
      assert.include(next, 'For this project:\n> Run the tests with vitest.')
      assert.isTrue(next.indexOf(CHANGED) < next.indexOf('and now?'))
      const after = yield* say(threadId, 'thanks')
      assert.notInclude(after, SAID)

      // Taken away, it is told so, once.
      yield* instruct(null, '')
      yield* instruct(projectId, '')
      assert.include(yield* say(threadId, 'still there?'), 'The person took their own instructions away')
      assert.notInclude(yield* say(threadId, 'bye'), 'instructions away')
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )
})

describe("a task's lead and its reviewer, as the person's instructions are", () => {
  it.live('tells the lead them from its next turn once the person changes them, once', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const projectId = yield* opened
        const window = yield* windowClient
        const sql = yield* SqlClient.SqlClient
        yield* instruct(null, EVERYWHERE)
        const task = yield* window.CreateTask({ commandId: commandId(), projectId, title: 'Fix the layout' })
        yield* window.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'claude-code' })
        const sent = (body: string) =>
          Effect.gen(function* () {
            yield* window.Send({ commandId: commandId(), threadId: task.threadId, body, disposition: 'after_current' })
            const [turn] = yield* until(
              sql<{ prompt: string; state: string }>`
                SELECT d.prompt, d.state FROM turn_deliveries d JOIN turn_delivery_inputs i ON i.delivery_id = d.id
                JOIN user_inputs u ON u.id = i.user_input_id WHERE u.thread_id = ${task.threadId} AND u.body = ${body}`,
              (rows) => rows[0]?.state === 'completed',
            )
            return turn?.prompt ?? ''
          })
        const SAID = "The person's own instructions, in their words"
        const CHANGED = 'The person changed their own instructions.'
        assert.notInclude(yield* sent('hello'), CHANGED)

        // Changed between its turns, its next is told them whole, first; the turn after, nothing again.
        yield* instruct(projectId, HERE)
        const next = yield* sent('and now?')
        assert.include(next, `${CHANGED} These are them as they stand now, in place of any you were given before:\n\n${SAID}`)
        assert.include(next, 'For every project:\n> Write in British English.')
        assert.include(next, 'For this project:\n> Run the tests with bun.')
        assert.notInclude(yield* sent('thanks'), SAID)
      }),
    ).pipe(Effect.provide(served(runtime()))),
  )

  it.live('gives them to the lead in its brief, and not to the reviewer', () => {
    const agent = script({
      lead: [
        [
          { commit: 'notes.txt', message: 'Add notes' },
          { call: 'finish_step', input: { summary: 'Added notes.', built: 'A file of notes.' } },
        ],
      ],
      reviewer: [[{ call: 'report_review', input: { verdict: 'pass', summary: 'It holds.' } }]],
    })
    return Effect.gen(function* () {
      const projects = yield* Projects
      const plans = yield* Plans
      const instance = yield* Instance
      const projectId = yield* opened
      yield* instruct(null, EVERYWHERE)
      yield* instruct(projectId, HERE)
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Add notes',
        description: 'A file of notes.',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId,
        taskId: created.taskId,
        steps: [
          { key: 'implement', agentId: 'claude-code', model: null, skipped: false },
          { key: 'review', agentId: 'codex', model: null, skipped: false },
        ],
        reason: null,
        actorId: instance.personId,
        end: null,
      })
      yield* plans.start(planId, instance.personId)
      const reports = Effect.map(Effect.orDie((yield* Queries).thread(created.threadId)), (snapshot) =>
        snapshot.items.filter((item) => item.kind === 'step_result' && item.content.step === 'review'),
      )
      yield* until(reports, (all) => all.length > 0)
      played(agent)

      const lead = agent.given.find((one) => one.role === 'lead')?.prompt ?? assert.fail('no lead brief')
      assert.include(
        lead,
        'For every project:\n> Write in British English.\n>\n> Keep commits small.\n\nFor this project:\n> Run the tests with bun.',
      )
      const reviewer = agent.given.find((one) => one.role === 'reviewer')?.prompt ?? assert.fail('no reviewer brief')
      assert.notInclude(reviewer, "The person's own instructions")
      assert.notInclude(reviewer, 'Run the tests with bun.')
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', { script: agent })))))
  })
})
