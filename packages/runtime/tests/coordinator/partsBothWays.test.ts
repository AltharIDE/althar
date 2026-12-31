import { execFileSync } from 'node:child_process'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../src/connections/connections'
import { Coordinator } from '../../src/coordinator/coordinator'
import { Instance } from '../../src/store/instance/instance'
import { Models } from '../../src/agents/models/models'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import { partsOfTask, savePreset } from '../../src/agents/models/presets'
import { offerable } from '../../src/workflow/reviews/offer'
import { Runs } from '../../src/workflow/runs/runs'
import { PlanParameters } from '../../src/store/plans/parameters'
import { Sessions } from '../../src/sessions/sessions'
import * as Runtime from '../../src/runtime'
import type { ToolAccess } from '../../src/agents/tools/toolServer'
import { commandId, refusal, served, socketClient as socket } from '../support/socket'
import { callTool, fakeConnectors, HOST, hosted, items, notices, runtime, until } from '../support/support'
import { identify } from '@althar/testing'

/*
 * Every part of a task changes either way on the person's word to its lead (a task is a conversation plus parts; the person's
 * note of 12 November): a prototype becomes a change in one move, its reviewer added and its pull request ending set, and Ship
 * then runs the review and opens the pull request; a change goes back to a prototype, its review off and its pull request
 * staying open as it is, nothing more going to it until it is a change again; the ending, the reviewer and the lead change on the lead's own task, with nothing refused.
 */

const bareWith = (github: FakeService, fake: Parameters<typeof runtime>[1] = {}) =>
  runtime(':memory:', fake, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })

const runtimeWith = (github: FakeService, fake: Parameters<typeof runtime>[1] = {}) =>
  Queries.layer.pipe(Layer.provideMerge(bareWith(github, fake)))

const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd }).toString().trim()

const onGitHub = () => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  return { working, bare, github }
}

const cards = (projectId: string) =>
  Effect.gen(function* () {
    const snapshot = yield* Effect.orDie((yield* Queries).coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

const planOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ parameters: string }>`
      SELECT parameters FROM task_plans WHERE task_id = ${taskId} ORDER BY proposed_at DESC LIMIT 1`
    return yield* Schema.decodeUnknownEffect(Schema.fromJsonString(PlanParameters))(row?.parameters ?? '')
  })

/** The state of the task's latest review, of any run of it. */
const reviewOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ state: string }>`
      SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
      JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${taskId} AND n.node_key = 'review' ORDER BY a.rowid DESC LIMIT 1`
    return row?.state
  })

/**
 * A task the coordinator planned, run to its ending: with its review, or, `prototype`, with none and ending with its branch;
 * or, `reviewing`, a change whose review is under way, held there until something stops it.
 */
const finished = (working: string, prototype: boolean, reviewing = false) =>
  Effect.gen(function* () {
    const instance = yield* Instance
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const coordinator = yield* Coordinator
    const threadId = yield* coordinator.thread(project.projectId)
    const body = `Add a retry. ${prototype ? '[coordinator:plan-no-review] ' : ''}[coordinator:plan] [lead:finish] [lead:edit] ${reviewing ? '[review:wait]' : '[review:pass]'}`
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
    const [card] = yield* until(cards(project.projectId), (all) => all[0] !== undefined && all[0].plan !== null)
    const task = card ?? assert.fail('no card')
    // A prototype's shape: no review, ending with its branch, as the Prototype preset plans it.
    if (prototype) yield* (yield* Runs).reshape({ taskId: task.taskId, end: 'none', actorId: instance.personId })
    if (reviewing) yield* until(reviewOf(task.taskId), (state) => state === 'running')
    else yield* until(cards(project.projectId), (all) => all[0]?.phase === 'ready')
    const sql = yield* SqlClient.SqlClient
    const [session] = yield* sql<{ id: string }>`
      SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY started_at DESC LIMIT 1`
    const lead: ToolAccess = {
      role: 'lead',
      projectId: project.projectId,
      threadId: task.threadId,
      sessionId: session?.id ?? '',
      taskId: task.taskId,
    }
    return { projectId: project.projectId, taskId: task.taskId, threadId: task.threadId, lead }
  })

describe('a task’s parts, both ways, on its lead’s word', () => {
  it.live('preserves a composer-selected lead when make_it_a_change configures its review and ending', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working, true)
      yield* (yield* Sessions).switchAgent({ threadId: task.threadId, agentId: 'codex', model: 'large', effort: 'low' })
      const said = yield* callTool(task.lead, 'make_it_a_change', {
        title: 'Add a retry',
        output: 'draft',
        review: { agent: 'claude-code', model: 'large', effort: 'high' },
      })
      assert.notInclude(said, 'Error', said)
      const shown = yield* (yield* Queries).thread(task.threadId)
      assert.strictEqual(shown.session?.agentId, 'codex')
      assert.isNull(shown.session?.nextLead)
      assert.deepInclude(
        (yield* planOf(task.taskId)).steps.find((step) => step.key === 'review'),
        {
          agentId: 'claude-code',
          model: 'large',
          effort: 'high',
          skipped: false,
        },
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  for (const tool of ['change_part', 'change_lead'] as const) {
    it.live(`changes only the reviewer through ${tool} after the composer switched its lead`, () => {
      const { working, github } = onGitHub()
      return Effect.gen(function* () {
        const task = yield* finished(working, true)
        const sessions = yield* Sessions
        yield* sessions.switchAgent({ threadId: task.threadId, agentId: 'codex', model: 'large', effort: 'low' })
        const access: ToolAccess = {
          role: 'coordinator',
          projectId: task.projectId,
          threadId: yield* (yield* Coordinator).thread(task.projectId),
          sessionId: 'none',
          taskId: null,
        }
        const review = { agent: 'claude-code', model: 'large', effort: 'high' }
        const said = yield* callTool(access, tool, {
          task: 'add-a-retry',
          ...(tool === 'change_part' ? { part: 'checked_by' } : {}),
          review,
        })
        assert.notInclude(said, 'Error', said)
        const shown = yield* (yield* Queries).thread(task.threadId)
        assert.strictEqual(shown.session?.agentId, 'codex')
        assert.isNotNull(shown.session)
        assert.isNull(shown.session?.nextLead)
        assert.deepInclude(
          (yield* planOf(task.taskId)).steps.find((step) => step.key === 'review'),
          {
            agentId: 'claude-code',
            model: 'large',
            effort: 'high',
            skipped: false,
          },
        )
      }).pipe(Effect.provide(runtimeWith(github)))
    })
  }

  it.live('sets the requested reviewer and effort while becoming a Change, with one configuration line before review runs', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working, true)
      const models = yield* Models
      yield* until(models.catalog, (catalog) =>
        catalog.some(
          (agent) =>
            agent.agentId === 'codex' &&
            agent.models.some((model) => model.id === 'gpt-6-1-sol' && model.efforts.some((effort) => effort.id === 'medium')),
        ),
      )
      const before = (yield* notices(task.threadId)).length
      const said = yield* callTool(task.lead, 'change_part', {
        part: 'preset',
        preset: 'Change',
        review: { agent: 'codex', model: 'gpt-6-1-sol', effort: 'medium' },
        why: 'the person asked for Sol at medium',
      })
      const plan = yield* planOf(task.taskId)
      assert.deepInclude(
        plan.steps.find((step) => step.key === 'review'),
        {
          agentId: 'codex',
          model: 'gpt-6-1-sol',
          effort: 'medium',
          skipped: false,
        },
      )
      assert.match(said, /reviewer set to GPT-6.1 Sol \(effort medium\)/)
      assert.notInclude(said, 'reviewed by')
      const changed = (yield* notices(task.threadId))
        .slice(before)
        .filter((one) => String(one['title']).startsWith('Its lead made it a Change:'))
      assert.lengthOf(changed, 1)
      assert.include(String(changed[0]?.['title']), 'reviewer set to GPT-6.1 Sol (effort medium)')
      assert.isUndefined(yield* reviewOf(task.taskId))
      assert.lengthOf(github.changes, 0)
    }).pipe(
      Effect.provide(
        runtimeWith(github, {
          models: [
            { id: 'small', name: 'Small' },
            { id: 'large', name: 'Large' },
            { id: 'gpt-6-1-sol', name: 'GPT-6.1 Sol' },
          ],
        }),
      ),
    )
  })

  it.live('rejects an invalid preset reviewer before changing the task’s ending or parts', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working, true)
      const before = yield* planOf(task.taskId)
      const noticesBefore = (yield* notices(task.threadId)).length
      const refused = yield* callTool(task.lead, 'change_part', {
        part: 'preset',
        preset: 'Change',
        review: { model: 'No such reviewer' },
        why: 'the person asked',
      })
      assert.include(refused, 'No model called')
      assert.deepStrictEqual(yield* planOf(task.taskId), before)
      assert.lengthOf(yield* notices(task.threadId), noticesBefore)
      assert.lengthOf(github.changes, 0)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  /** A preset of its own that ends ready for review, by `reviewer`. */
  const ready = (reviewer: string | null) =>
    Effect.gen(function* () {
      yield* savePreset({
        name: 'Straight to review',
        parts: { folder: 'worktree', checked: 'before', end: 'ready', shelf: 'scratch', lead: null, reviewer, brief: '' },
        projectId: null,
        fromTaskId: null,
        actorId: (yield* Instance).personId,
      })
    })

  it.live('rejects a preset whose own reviewer isn’t there before anything of it changes', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working, true)
      yield* ready('codex/no-such-model')
      const before = yield* planOf(task.taskId)
      const refused = yield* callTool(task.lead, 'change_part', { part: 'preset', preset: 'Straight to review', why: 'the person asked' })
      assert.include(refused, 'no-such-model')
      assert.deepStrictEqual(yield* planOf(task.taskId), before)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('changes nothing where the host doesn’t mark its pull request ready, by its preset or its ending', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working, false)
      yield* until(cards(task.projectId), (all) => all[0]?.change?.state === 'open')
      yield* ready(null)
      const before = yield* planOf(task.taskId)
      for (const asked of [
        { part: 'preset', preset: 'Straight to review' },
        { part: 'ending', end: 'ready' },
      ]) {
        github.failNext('markReady', 'rejected')
        const said = yield* callTool(task.lead, 'change_part', { ...asked, why: 'the person asked' })
        assert.notMatch(said, /made it|changed its parts/, said)
        assert.isTrue(github.changes[0]?.draft)
        assert.deepStrictEqual(yield* planOf(task.taskId), before)
      }
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('gives a task that reviews someone else’s pull request no other shape, and changes nothing of it', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working, true)
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE task_plans SET parameters = json_set(parameters, '$.reads', json('true')) WHERE task_id = ${task.taskId}`
      const before = yield* planOf(task.taskId)
      for (const preset of ['Review a PR', 'Change']) {
        const refused = yield* callTool(task.lead, 'change_part', { part: 'preset', preset, why: 'the person asked' })
        assert.include(refused, 'reviews someone else’s pull request')
        assert.deepStrictEqual(yield* planOf(task.taskId), before)
      }
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('makes a prototype a change in one move, and Ship then runs the review and opens its pull request', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working, true)
      // A prototype: its branch pushed, no review and no pull request.
      assert.lengthOf(github.changes, 0)
      assert.include(git(bare, 'branch', '--list'), 'althar/add-a-retry')
      assert.isTrue((yield* cards(task.projectId))[0]?.reviewerChange === 'now')

      yield* callTool(task.lead, 'rename_task', { task_id: task.taskId, title: 'Prototype retry behavior' })
      // "Make it a real change": one call, on the lead's own task, with nothing asked of the person.
      const said = yield* callTool(task.lead, 'change_part', { part: 'preset', preset: 'Change', why: 'the person asked' })
      assert.match(said, /^add-a-retry: made it a Change: reviewer set to .+, ending in a draft pull request\./)
      assert.match(said, /Ship runs its review, then opens its pull request/)
      assert.include(said, "Review add-a-retry's current title, “Prototype retry behavior”")
      assert.include(said, 'call rename_task')
      // The agent chooses the words; reshaping alone never rewrites a title that might still fit.
      assert.strictEqual((yield* cards(task.projectId))[0]?.title, 'Prototype retry behavior')
      yield* callTool(task.lead, 'rename_task', { task_id: task.taskId, title: 'Add configurable retries' })
      const plan = yield* planOf(task.taskId)
      assert.deepStrictEqual(
        plan.steps.map((step) => [step.key, step.skipped]),
        [
          ['implement', false],
          ['review', false],
        ],
      )
      assert.strictEqual(plan.end, 'draft')
      assert.isTrue(
        (yield* notices(task.threadId)).some((one) => String(one['title']).startsWith('Its lead made it a Change: reviewer set to ')),
      )
      // Nothing is up as a pull request, so no review runs before Ship.
      assert.lengthOf(github.changes, 0)

      // Ship, as the person's button or ship_task on their word: the review runs, then the pull request opens.
      yield* callTool(task.lead, 'ship_task', { why: 'the person asked' })
      const [opened] = yield* until(
        Effect.sync(() => github.changes),
        (all) => all.length === 1,
      )
      assert.deepStrictEqual([opened?.source, opened?.draft], ['althar/add-a-retry', true])
      assert.strictEqual(opened?.title, 'Add configurable retries')
      // Its review ran first, over everything since the task started.
      const reviewed = (yield* items(task.threadId)).find((item) => item.kind === 'step_result' && item.content.step === 'review')
      assert.strictEqual(reviewed?.kind === 'step_result' ? reviewed.content.verdict : undefined, 'pass')
      const [card] = yield* until(cards(task.projectId), (all) => all[0]?.phase === 'ready' && all[0].change !== null)
      assert.strictEqual(card?.reviewerChange, 'next_ship')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('makes a change a prototype again: its review off, its pull request open as it is, back to its branch', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working, false)
      const [card] = yield* until(cards(task.projectId), (all) => all[0]?.change?.state === 'open')
      assert.isTrue(card?.change?.draft)

      // Ready for review, then the reviewer changed, then back to a prototype: each on the lead's own word.
      assert.match(
        yield* callTool(task.lead, 'change_part', { part: 'ending', end: 'ready', why: 'the person asked' }),
        /ending in a pull request ready for review, PR #1 marked ready for review/,
      )
      assert.isFalse(github.changes[0]?.draft)
      // Back to a draft: no host turns one back, so it stays ready, and the next opens as a draft.
      assert.match(
        yield* callTool(task.lead, 'change_part', { part: 'ending', end: 'draft', why: 'the person asked' }),
        /ending in a draft pull request, PR #1 stays ready for review, and the next opens as a draft/,
      )
      assert.isFalse(github.changes[0]?.draft)
      assert.match(
        yield* callTool(task.lead, 'change_part', { part: 'checked_by', review: { agent: 'claude-code' }, why: 'the person asked' }),
        /reviewer set to .+, reading what ships next/,
      )
      const said = yield* callTool(task.lead, 'change_part', { part: 'preset', preset: 'Prototype', why: 'the person asked' })
      assert.match(said, /made it a Prototype: no review, ending with its branch, PR #1 stays open as it is/)
      assert.strictEqual(github.changes[0]?.state, 'open')
      // Removing its pull request as a part is what closes it, its branch staying.
      assert.match(
        yield* callTool(task.lead, 'remove_part', { part: 'ending', why: 'the person said to close it' }),
        /PR #1 closed, its branch staying/,
      )
      assert.strictEqual(github.changes[0]?.state, 'closed')
      const plan = yield* planOf(task.taskId)
      assert.strictEqual(plan.end, 'none')
      assert.isTrue(plan.steps.every((step) => step.key !== 'review' || step.skipped))
      // Its lead stays: change_lead changes it, on the lead's own task too.
      assert.match(
        yield* callTool(task.lead, 'change_lead', { lead: { agent: 'codex' }, why: 'the person asked' }),
        /changed the lead to .+\. It takes over from its next turn\./,
      )
      assert.strictEqual((yield* planOf(task.taskId)).steps.find((step) => step.key === 'implement')?.agentId, 'codex')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('takes the review off and puts it back, and makes it a chat, all on the lead’s own task', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working, true)
      assert.match(
        yield* callTool(task.lead, 'add_part', { part: 'checked_by', why: 'the person asked for a review' }),
        /changed its parts: reviewer set to /,
      )
      assert.match(yield* callTool(task.lead, 'remove_part', { part: 'checked_by', why: 'the person said no review' }), /no review/)
      assert.isTrue((yield* planOf(task.taskId)).steps.every((step) => step.key !== 'review' || step.skipped))
      const said = yield* callTool(task.lead, 'change_part', { part: 'preset', preset: 'Chat', why: 'the person asked' })
      assert.match(said, /made it a Chat: nothing going up until it ships, on Scratch/)
      const plan = yield* planOf(task.taskId)
      assert.deepStrictEqual([plan.end ?? null, plan.here], [null, true])
      // And back to a change, from a chat.
      assert.match(
        yield* callTool(task.lead, 'change_part', { part: 'preset', preset: 'Change', why: 'the person asked' }),
        /made it a Change: reviewer set to .+, ending in a draft pull request, on the board/,
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('makes a change a chat while its review runs: the review stops, and nothing of it goes up', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working, false, true)
      assert.notInclude(git(bare, 'branch', '--list'), 'althar/add-a-retry')
      const said = yield* callTool(task.lead, 'change_part', { part: 'preset', preset: 'Chat', why: 'the person asked' })
      assert.match(said, /made it a Chat: no review, nothing going up until it ships, on Scratch/)
      yield* until(cards(task.projectId), (all) => all[0]?.phase === 'ready')
      assert.strictEqual(yield* reviewOf(task.taskId), 'cancelled')
      // Its run ended as a chat ends, here: no branch pushed, no pull request opened (and closed again) on the way.
      assert.notInclude(git(bare, 'branch', '--list'), 'althar/add-a-retry')
      assert.lengthOf(github.changes, 0)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('makes a change a prototype while its review runs: its branch goes up, and no pull request opens', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working, false, true)
      const said = yield* callTool(task.lead, 'change_part', { part: 'preset', preset: 'Prototype', why: 'the person asked' })
      assert.match(said, /made it a Prototype: no review, ending with its branch/)
      yield* until(cards(task.projectId), (all) => all[0]?.phase === 'ready')
      assert.strictEqual(yield* reviewOf(task.taskId), 'cancelled')
      assert.include(git(bare, 'branch', '--list'), 'althar/add-a-retry')
      assert.lengthOf(github.changes, 0)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('keeps the ending the person asked for in a preset saved from the task, and follows the project again on its word', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const instance = yield* Instance
      const task = yield* finished(working, false)
      // Taken from the project: a preset saved from it follows the project.
      assert.isUndefined((yield* partsOfTask(task.taskId)).parts.end)
      // Asked for, even the project's own: the person's, which a preset saved from it keeps.
      yield* callTool(task.lead, 'change_part', { part: 'ending', end: 'draft', why: 'the person asked' })
      assert.strictEqual((yield* partsOfTask(task.taskId)).parts.end, 'draft')
      // A preset whose ending is the project's follows the project again, though the ending is the same.
      yield* callTool(task.lead, 'change_part', { part: 'preset', preset: 'Change', why: 'the person asked' })
      assert.isUndefined((yield* partsOfTask(task.taskId)).parts.end)
      // Ready, saved as a preset, and that preset applied after another ending: ready again, and still the person's.
      yield* callTool(task.lead, 'change_part', { part: 'ending', end: 'ready', why: 'the person asked' })
      const saved = yield* partsOfTask(task.taskId)
      assert.strictEqual(saved.parts.end, 'ready')
      yield* savePreset({ name: 'Ready change', parts: saved.parts, projectId: null, fromTaskId: null, actorId: instance.personId })
      yield* callTool(task.lead, 'change_part', { part: 'ending', end: 'branch', why: 'the person asked' })
      assert.strictEqual((yield* planOf(task.taskId)).end, 'none')
      assert.match(
        yield* callTool(task.lead, 'change_part', { part: 'preset', preset: 'Ready change', why: 'the person asked' }),
        /made it a Ready change: .*ending in a pull request ready for review/,
      )
      const plan = yield* planOf(task.taskId)
      assert.deepStrictEqual([plan.end, plan.endChosen], ['ready', true])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it('offers a review to the fast lane’s work too: one never run before the merge isn’t done', () => {
    const facts = {
      taskId: 't',
      open: true,
      steps: [
        { key: 'implement' as const, agentId: 'claude-code', model: null, skipped: false },
        { key: 'review' as const, agentId: 'codex', model: null, skipped: true },
      ],
      reviewsAfterMerge: true,
      reads: false,
      pulls: [],
    }
    assert.isUndefined(offerable(facts))
    assert.strictEqual(offerable({ ...facts, reads: true }), 'no_review_of_its_own')
  })

  it.live('changes the reviewer of a plan not started yet, rather than asking for a new plan', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const instance = yield* Instance
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const coordinator = yield* Coordinator
      const threadId = yield* coordinator.thread(project.projectId)
      const body = 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]'
      yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
      const [card] = yield* until(cards(project.projectId), (all) => all[0]?.phase === 'planned')
      const access: ToolAccess = {
        role: 'coordinator',
        projectId: project.projectId as ProjectId,
        threadId,
        sessionId: 'none',
        taskId: null,
      }
      assert.match(
        yield* callTool(access, 'change_lead', { task: card?.taskId ?? '', review: { agent: 'codex' }, why: 'the person asked' }),
        /changed the review to /,
      )
      assert.isTrue((yield* planOf(card?.taskId ?? '')).steps.some((step) => step.key === 'review' && !step.skipped))
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a task’s shape from a socket, which gives none of the person’s word', () => {
  it.live('is refused where it would mark an open draft pull request ready, and nothing of it changes', () => {
    const { working, github } = onGitHub()
    return Effect.scoped(
      Effect.gen(function* () {
        const task = yield* finished(working, false)
        yield* until(cards(task.projectId), (all) => all[0]?.change?.state === 'open')
        // A preset that ends ready, as a socket may save one.
        yield* savePreset({
          name: 'Straight to review',
          parts: { folder: 'worktree', checked: 'before', end: 'ready', shelf: 'scratch', lead: null, reviewer: null, brief: '' },
          projectId: null,
          fromTaskId: null,
          actorId: (yield* Instance).personId,
        })
        const client = yield* socket
        assert.strictEqual(
          yield* refusal(client.ShapeTask({ commandId: commandId(), taskId: task.taskId, preset: 'Straight to review' })),
          'PersonRequired',
        )
        assert.isTrue(github.changes[0]?.draft)
        assert.strictEqual((yield* planOf(task.taskId)).end, 'draft')
      }),
    ).pipe(Effect.provide(served(bareWith(github))))
  })

  it.live('is refused where it would stop the review under way', () => {
    const { working, github } = onGitHub()
    return Effect.scoped(
      Effect.gen(function* () {
        const task = yield* finished(working, false, true)
        const client = yield* socket
        assert.strictEqual(
          yield* refusal(client.ShapeTask({ commandId: commandId(), taskId: task.taskId, preset: 'Chat' })),
          'PersonRequired',
        )
        assert.strictEqual(yield* reviewOf(task.taskId), 'running')
        assert.isTrue((yield* planOf(task.taskId)).steps.some((step) => step.key === 'review' && !step.skipped))
      }),
    ).pipe(Effect.provide(served(bareWith(github))))
  })

  it.live('is refused where it would drop the review after the merge, and goes where it takes no word of theirs', () => {
    const { working, github } = onGitHub()
    return Effect.scoped(
      Effect.gen(function* () {
        const task = yield* finished(working, true)
        const client = yield* socket
        // A prototype becomes a chat from a socket: no pull request marked ready, no review stopped or dropped.
        assert.isUndefined(yield* refusal(client.ShapeTask({ commandId: commandId(), taskId: task.taskId, preset: 'Chat' })))
        assert.isTrue((yield* planOf(task.taskId)).here)
        yield* (yield* Runs).reshape({
          taskId: task.taskId,
          afterMerge: { key: 'review', agentId: 'codex', model: null, skipped: true },
          actorId: (yield* Instance).personId,
        })
        assert.strictEqual(
          yield* refusal(client.ShapeTask({ commandId: commandId(), taskId: task.taskId, preset: 'Prototype' })),
          'PersonRequired',
        )
        assert.isTrue((yield* planOf(task.taskId)).reviewAfterMerge)
      }),
    ).pipe(Effect.provide(served(bareWith(github))))
  })

  it.live('is a team changed, but never a review under way taken off, nor one skipped', () => {
    const { working, github } = onGitHub()
    return Effect.scoped(
      Effect.gen(function* () {
        const task = yield* finished(working, false, true)
        const client = yield* socket
        const review = (yield* planOf(task.taskId)).steps.find((step) => step.key === 'review') ?? assert.fail('no review')
        // Its review taken off in the team dialog, or skipped: each stops the review under way, so each is the person's.
        assert.strictEqual(
          yield* refusal(client.ChangeTeam({ commandId: commandId(), taskId: task.taskId, steps: [{ ...review, skipped: true }] })),
          'PersonRequired',
        )
        assert.strictEqual(yield* refusal(client.SkipReview({ commandId: commandId(), taskId: task.taskId })), 'PersonRequired')
        assert.strictEqual(yield* reviewOf(task.taskId), 'running')
        assert.isTrue((yield* planOf(task.taskId)).steps.some((step) => step.key === 'review' && !step.skipped))
        // Another reviewer for it is no review taken off: a socket may.
        assert.isUndefined(
          yield* refusal(
            client.ChangeTeam({
              commandId: commandId(),
              taskId: task.taskId,
              steps: [{ ...review, agentId: review.agentId === 'codex' ? 'claude-code' : 'codex', model: null }],
            }),
          ),
        )
      }),
    ).pipe(Effect.provide(served(bareWith(github))))
  })

  it.live('is a team changed, but never the review after the merge dropped', () => {
    const { working, github } = onGitHub()
    return Effect.scoped(
      Effect.gen(function* () {
        const task = yield* finished(working, true)
        const step = { key: 'review' as const, agentId: 'codex', model: null, skipped: true }
        yield* (yield* Runs).reshape({ taskId: task.taskId, afterMerge: step, actorId: (yield* Instance).personId })
        const client = yield* socket
        // Its review taken off in the team dialog: nothing reads it after the merge either, so it is the person's.
        assert.strictEqual(
          yield* refusal(client.ChangeTeam({ commandId: commandId(), taskId: task.taskId, steps: [{ ...step, agentId: 'claude-code' }] })),
          'PersonRequired',
        )
        assert.isTrue((yield* planOf(task.taskId)).reviewAfterMerge)
        // Its review read before it ships instead is more review, not less: a socket may.
        assert.isUndefined(
          yield* refusal(client.ChangeTeam({ commandId: commandId(), taskId: task.taskId, steps: [{ ...step, skipped: false }] })),
        )
        assert.isTrue((yield* planOf(task.taskId)).steps.some((one) => one.key === 'review' && !one.skipped))
      }),
    ).pipe(Effect.provide(served(bareWith(github))))
  })
})
