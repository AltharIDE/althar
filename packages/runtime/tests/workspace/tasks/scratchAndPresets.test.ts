import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Client } from '@modelcontextprotocol/sdk/client/index.js'
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Policies } from '../../../src/policy/policies'
import { partsOfTask, presetsIn, savePreset } from '../../../src/agents/models/presets'
import { Projects } from '../../../src/workspace/projects/projects'
import { touchCard } from '../../../src/store/threads/cards'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { shelve } from '../../../src/workspace/tasks/scratch'
import { Sessions } from '../../../src/sessions/sessions'
import { ToolServer, type ToolAccess } from '../../../src/agents/tools/toolServer'
import { setUpOf } from '../../../src/workspace/launches/setups'
import { callTool, fakeConnectors, HOST, hosted, items, runtime, until } from '../../support/support'
import { knownModels } from '../../support/knownModels'

/*
 * Chats on Scratch, the parts tools and presets (a task is a conversation
 * plus parts): a chat the coordinator starts sits on Scratch until it takes a
 * worktree, and moves to the board saying so; a preset is saved from a task,
 * and the coordinator offers one once the person sets up the same parts twice.
 */

const runtimeWith = (github: FakeService, countdown?: Duration.Duration) =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        ':memory:',
        {},
        {
          connectors: fakeConnectors({ github }),
          listenEvery: Duration.hours(1),
          ...(countdown === undefined ? {} : { countdown }),
        },
      ),
    ),
  )

const cards = (projectId: string) =>
  Effect.gen(function* () {
    const snapshot = yield* Effect.orDie((yield* Queries).coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

const opened = (working: string) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const threadId = yield* (yield* Coordinator).thread(project.projectId)
    const coordinator: ToolAccess = { role: 'coordinator', projectId: project.projectId, threadId, sessionId: 'none', taskId: null }
    return { projectId: project.projectId, threadId, coordinator }
  })

describe('a chat on Scratch', () => {
  it.live('sits off the board until it takes a worktree, then moves there, saying so', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(working)
      yield* callTool(coordinator, 'start_task', {
        title: 'How does retry work?',
        description: 'Look. [lead:finish]',
        lead: { agent: 'claude-code' },
      })
      const [chat] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      assert.isTrue(chat?.scratch === true)
      assert.strictEqual(chat?.plan?.preset, 'Chat')
      // Scratch lists it by its latest exchange: its lead's last word.
      const [said] = yield* until(cards(projectId), (all) => all[0]?.latest !== undefined)
      assert.strictEqual(said?.latest?.by, 'lead')
      yield* until(
        Effect.flatMap(Sessions, (sessions) => sessions.busy(chat?.threadId ?? '')),
        (busy) => !busy,
      )
      // Its lead has to write: it takes a worktree, and the chat goes to the board.
      const sql = yield* SqlClient.SqlClient
      const [lead] = yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${chat?.threadId ?? ''} LIMIT 1`
      const access: ToolAccess = {
        role: 'lead',
        projectId,
        threadId: chat?.threadId ?? '',
        sessionId: lead?.id ?? '',
        taskId: chat?.taskId ?? '',
      }
      assert.match(yield* callTool(access, 'add_part', { part: 'folder', why: 'To write the fix.' }), /^Took a worktree: .* is on althar\//)
      const [moved] = yield* until(cards(projectId), (all) => all[0]?.scratch !== true)
      assert.isUndefined(moved?.scratch)
      assert.isTrue(
        (yield* items(chat?.threadId ?? '')).some(
          (item) => item.kind === 'notice' && item.content.title === 'On the board now: it took a worktree.',
        ),
      )
      // The person, or a lead, can put it back on Scratch; running someone's code is never a lead's to say.
      assert.include(
        yield* callTool(access, 'change_part', { part: 'shelf', shelf: 'scratch', why: 'Just talking now.' }),
        'on Scratch now',
      )
      assert.isTrue((yield* cards(projectId))[0]?.scratch === true)
      assert.include(yield* callTool(access, 'change_part', { part: 'access', why: 'Run it.' }), 'the person’s word alone')
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('an aside’s answer', () => {
  it.live('is its lead’s report, not what it says after reporting, and its reply once the person asks it more', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(working)
      yield* callTool(coordinator, 'start_task', {
        title: 'How does retry work?',
        description: 'Look. [lead:finish]',
        lead: { agent: 'claude-code' },
      })
      // Its lead reports with finish_step, then says what Althar answered it: those words are the last it said, not its answer.
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0]?.latest?.by === 'lead')
      assert.match(ready?.latest?.said ?? '', /^Althar has your summary/)
      assert.strictEqual(ready?.answer, 'Did the task.')
      const threadId = ready?.threadId ?? ''
      yield* until(
        Effect.flatMap(Sessions, (sessions) => sessions.busy(threadId)),
        (busy) => !busy,
      )
      // Asked more, its reply is the answer now, the report standing as the first answer's.
      yield* Effect.flatMap(Sessions, (sessions) =>
        Effect.flatMap(Runtime.envelope('thread.send', { threadId, body: 'And on a timeout?' }), (envelope) =>
          sessions.send({ envelope, threadId, body: 'And on a timeout?', disposition: 'after_current' }),
        ),
      )
      const [asked] = yield* until(cards(projectId), (all) => all[0]?.latest?.by === 'lead' && all[0]?.answer !== 'Did the task.')
      assert.strictEqual(asked?.summary, 'Did the task.')
      assert.strictEqual(asked?.answer, asked?.latest?.said)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a chat’s copy', () => {
  it.live('is never set up while it is an aside, whatever its lead runs: made a task, it is, before its next turn', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(working)
      const sql = yield* SqlClient.SqlClient
      yield* callTool(coordinator, 'start_task', {
        title: 'Talk it over',
        description: 'Talk. [lead:finish]',
        lead: { agent: 'claude-code' },
      })
      const [chat] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      // Started by the coordinator, it was made on Scratch: its setup, begun as it was made, never ran.
      assert.isTrue(chat?.scratch === true)
      const setupOf = sql<{ setup: string | null }>`SELECT setup FROM folders WHERE task_id = ${chat?.taskId ?? ''}`
      assert.isNull((yield* setupOf)[0]?.setup ?? null)
      // Its lead runs something, and its turn ends: still nothing set up, then or before the turn after.
      const sessions = yield* Sessions
      const say = (body: string) =>
        Effect.gen(function* () {
          yield* sessions.send({
            envelope: yield* Runtime.envelope('thread.send', { threadId: chat?.threadId ?? '' }),
            threadId: chat?.threadId ?? '',
            body,
          })
          yield* until(sessions.busy(chat?.threadId ?? ''), (busy) => !busy)
        })
      yield* say('Run it. [lead:serve] [lead:finish]')
      yield* say('And now? [lead:finish]')
      assert.isNull((yield* setupOf)[0]?.setup ?? null)
      assert.isFalse((yield* items(chat?.threadId ?? '')).some((item) => item.kind === 'setup'))
      // Made a task, it is work: its copy is set up before its next turn.
      yield* shelve(chat?.taskId ?? '', null, (yield* Instance).personId)
      yield* say('Build it. [lead:finish]')
      yield* until(setupOf, (rows) => setUpOf(rows[0]?.setup ?? null) !== null)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('presets', () => {
  it.live('are saved from a task, and not offered for parts the coordinator planned, however alike', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { projectId, threadId } = yield* opened(working)
      const coordinator = yield* Coordinator
      const say = (body: string) =>
        Effect.gen(function* () {
          yield* coordinator.say({
            envelope: yield* Runtime.envelope('thread.send', { body }),
            threadId,
            body,
            disposition: 'after_current',
          })
        })
      yield* say('Add a retry. [coordinator:plan] [coordinator:plan-no-review] [lead:finish] [lead:edit]')
      const [first] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0].change !== null)
      // Saved from the task: its parts, team and the start of its brief.
      const instance = yield* Instance
      const { parts } = yield* partsOfTask(first?.taskId ?? '')
      // It ended as the project does (a draft, where it says nothing), so its preset leaves its ending to the project.
      assert.deepInclude(parts, { folder: 'worktree', checked: 'none', shelf: 'board' })
      assert.isUndefined(parts.end)
      yield* savePreset({ name: 'Quick change', parts, projectId: null, fromTaskId: first?.taskId ?? null, actorId: instance.personId })
      assert.include(
        (yield* presetsIn(projectId)).map((one) => one.name),
        'Quick change',
      )
      // Its card names it now, as the next with those parts.
      assert.strictEqual((yield* cards(projectId))[0]?.plan?.preset, 'Quick change')

      // The same parts again, as the coordinator planned them: nothing of the person's to keep, so nothing is offered.
      const sql = yield* SqlClient.SqlClient
      yield* sql`DELETE FROM presets`
      yield* say('Add a timeout. [coordinator:plan] [coordinator:plan-no-review] [lead:finish] [lead:edit]')
      const both = yield* until(cards(projectId), (all) => all.length === 2 && all.every((one) => one.phase === 'ready'))
      assert.isTrue(both.every((one) => one.presetOffer === undefined))
      const offered = yield* sql<{ id: string }>`SELECT id FROM record_events WHERE type = 'project.preset_offered'`
      assert.deepStrictEqual(offered, [])
      // One that stays in its copy, ending where the person chose, with nothing more said of it: its preset still names it.
      const personal = { projectId: null, fromTaskId: null, actorId: instance.personId }
      yield* savePreset({ name: 'Stays here', parts: { ...parts, folder: 'copy', end: 'here', lead: null }, ...personal })
      const here = JSON.stringify({ here: true, endChosen: true, preset: 'Stays here' })
      const taskId = first?.taskId ?? ''
      yield* sql`UPDATE task_plans SET parameters = json_remove(json_patch(parameters, ${here}), '$.end') WHERE task_id = ${taskId}`
      yield* touchCard(taskId)
      const named = Effect.map(cards(projectId), (all) => all.find((one) => one.taskId === taskId)?.plan?.preset)
      assert.strictEqual(yield* named, 'Stays here')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('are what the coordinator plans from, and picking another on the plan card changes its parts to match', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(working)
      const sql = yield* SqlClient.SqlClient
      // The coordinator lists them, and plans from the one that fits.
      assert.include(yield* callTool(coordinator, 'list_presets', {}), '- Small change: a worktree, reviewed before it ships')
      yield* callTool(coordinator, 'draft_task', { title: 'Fix a typo' })
      const said = yield* callTool(coordinator, 'propose_plan', {
        task: 'fix-a-typo',
        lead: { agent: 'codex', model: 'large' },
        review: { agent: 'claude-code' },
        preset: 'Small change',
      })
      assert.include(said, 'As Small change.')
      const plan = () =>
        Effect.map(
          sql<{
            id: string
            taskId: string
            parameters: string
          }>`SELECT id, task_id, parameters FROM task_plans ORDER BY rowid DESC LIMIT 1`,
          ([row]) => ({ id: row?.id ?? '', taskId: row?.taskId ?? '', parameters: JSON.parse(row?.parameters ?? '{}') }),
        )
      const first = yield* plan()
      yield* (yield* Plans).hold(first.id, (yield* Instance).personId)
      // Small change has no ending of its own: it ends as the project says (a draft where the project says nothing).
      assert.deepInclude(first.parameters, { end: 'draft', smallChange: true })
      assert.isUndefined(first.parameters.reviewAfterMerge)
      assert.deepStrictEqual(
        first.parameters.steps.map((step: { key: string; skipped: boolean }) => [step.key, step.skipped]),
        [
          ['implement', false],
          ['review', false],
        ],
      )
      const [card] = yield* until(cards(projectId), (all) => all[0]?.plan?.preset === 'Small change')
      assert.strictEqual(card?.plan?.preset, 'Small change')

      // Prototype, picked on its card: its ending and brief. It names no model, so the lead the plan had stays.
      const instance = yield* Instance
      assert.strictEqual(yield* (yield* Plans).applyPreset(first.id, 'Prototype', instance.personId), 'Prototype')
      const now = yield* plan()
      assert.deepInclude(now.parameters.steps[0], { agentId: 'codex', model: 'large' })
      assert.strictEqual(now.parameters.end, 'none')
      // The review Small change had is gone, not left as a skipped row to add back.
      assert.deepStrictEqual(
        now.parameters.steps.map((step: { key: string }) => step.key),
        ['implement'],
      )
      const [task] = yield* sql<{ description: string }>`SELECT description FROM tasks WHERE id = ${now.taskId}`
      assert.include(task?.description, 'A prototype: show the idea working, quickly.')
      yield* until(cards(projectId), (all) => all[0]?.plan?.preset === 'Prototype')
      // Tuned by the person, through the coordinator: their lead goes on a plan from it, and its card still names it.
      assert.match(
        yield* callTool(coordinator, 'tune_preset', { preset: 'prototype', lead: { agent: 'claude-code' }, brief: 'Mine.' }),
        /^Prototype is tuned as theirs: .*led by claude-code’s own model/,
      )
      assert.include(yield* callTool(coordinator, 'list_presets', {}), '- Prototype (built in, tuned by them):')
      yield* (yield* Plans).applyPreset(first.id, 'Prototype', instance.personId)
      assert.deepInclude((yield* plan()).parameters.steps[0], { agentId: 'claude-code', model: null })
      yield* until(cards(projectId), (all) => all[0]?.plan?.preset === 'Prototype')
      // Only a built-in one is tuned here; reset, it is the built-in again, naming no model.
      assert.include(yield* callTool(coordinator, 'tune_preset', { preset: 'Mine', brief: 'x' }), 'isn’t a built-in preset')
      assert.match(
        yield* callTool(coordinator, 'tune_preset', { preset: 'Prototype', reset: true }),
        /^Prototype is back to the built-in: .*the coordinator picks its lead/,
      )
      assert.notInclude(yield* callTool(coordinator, 'list_presets', {}), 'tuned by them')
      // Chat: a copy on Scratch, nothing checked.
      yield* (yield* Plans).applyPreset(first.id, 'Chat', instance.personId)
      const chat = yield* plan()
      assert.deepInclude(chat.parameters, { here: true, end: 'none' })
      const [shelved] = yield* sql<{ shelf: string | null }>`SELECT shelf FROM tasks WHERE id = ${now.taskId}`
      assert.strictEqual(shelved?.shelf, 'scratch')
      // A plan of work never becomes a review.
      const refused = yield* Effect.flip((yield* Plans).applyPreset(first.id, 'Review a PR', instance.personId))
      assert.include(String((refused as { message?: string }).message), 'Review a PR starts from a pull request')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('keep the reviewer a plan names, of its lead’s maker too, and say on the card where they put another on', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(working)
      const sql = yield* SqlClient.SqlClient
      yield* knownModels
      const reviewOf = (slug: string) =>
        Effect.map(
          sql<{ parameters: string }>`
            SELECT p.parameters FROM task_plans p JOIN tasks t ON t.id = p.task_id WHERE t.slug = ${slug} ORDER BY p.rowid DESC LIMIT 1`,
          ([row]) =>
            (
              JSON.parse(row?.parameters ?? '{}') as { steps: ReadonlyArray<{ key: string; agentId: string; model: string | null }> }
            ).steps.find((step) => step.key === 'review'),
        )
      // Led and reviewed on the same agent, by two models of one maker, from Change: its reviewer stays, and nothing is said.
      yield* callTool(coordinator, 'draft_task', { title: 'Merge when green' })
      yield* callTool(coordinator, 'propose_plan', {
        task: 'merge-when-green',
        lead: { agent: 'claude-code', model: 'small' },
        review: { agent: 'claude-code', model: 'large' },
        preset: 'Change',
      })
      assert.deepInclude(yield* reviewOf('merge-when-green'), { agentId: 'claude-code', model: 'large' })
      const kept = (yield* until(cards(projectId), (all) =>
        all.some((card) => card.slug === 'merge-when-green' && card.plan?.preset === 'Change'),
      )).find((card) => card.slug === 'merge-when-green')
      assert.isUndefined(kept?.plan?.reviewerNote)
      // Reviewed by its lead's own model, which checks nothing: another goes on, and its card says why.
      yield* callTool(coordinator, 'draft_task', { title: 'Own review' })
      yield* callTool(coordinator, 'propose_plan', {
        task: 'own-review',
        lead: { agent: 'claude-code', model: 'large' },
        review: { agent: 'claude-code', model: 'large' },
        preset: 'Change',
      })
      const swapped = yield* reviewOf('own-review')
      assert.isFalse(swapped?.agentId === 'claude-code' && swapped.model === 'large')
      const card = (yield* until(cards(projectId), (all) =>
        all.some((one) => one.slug === 'own-review' && one.plan?.reviewerNote !== undefined),
      )).find((one) => one.slug === 'own-review')
      assert.strictEqual(card?.plan?.reviewerNote, 'Instead of Claude Large, which leads it too')
    }).pipe(Effect.provide(runtimeWith(github, Duration.hours(1))))
  })

  it.live('name the one a plan was planned from on its card, whoever leads it, until its parts no longer have its shape', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(working)
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      yield* callTool(coordinator, 'draft_task', { title: 'Explore the team view' })
      // Codex's models known first, as the coordinator reads them before naming one.
      yield* until(callTool(coordinator, 'list_models', {}), (said) => said.includes('OpenAI\n- Large'))
      const said = yield* callTool(coordinator, 'propose_plan', {
        task: 'explore-the-team-view',
        lead: { agent: 'codex', model: 'large' },
        review: null,
        preset: 'Prototype',
      })
      assert.include(said, 'As Prototype.')
      const [row] = yield* sql<{ id: string; parameters: string }>`SELECT id, parameters FROM task_plans ORDER BY rowid DESC LIMIT 1`
      const plan = JSON.parse(row?.parameters ?? '{}') as {
        steps: ReadonlyArray<{ key: 'implement' | 'review'; agentId: string; model: string | null; skipped: boolean }>
      }
      assert.strictEqual((yield* until(cards(projectId), (all) => all[0]?.plan != null))[0]?.plan?.preset, 'Prototype')
      // Another lead than the preset names, as the coordinator or the person picks one: still the prototype it was planned as.
      const led = plan.steps.map((step) => (step.key === 'implement' ? { ...step, agentId: 'codex', model: 'large' } : step))
      yield* (yield* Plans).change(row?.id ?? '', led, instance.personId)
      yield* until(cards(projectId), (all) => all[0]?.plan?.steps[0]?.agentId === 'codex')
      assert.strictEqual((yield* cards(projectId))[0]?.plan?.preset, 'Prototype')
      // Pointed at a pull request, it is a prototype no longer: its card names what its parts are.
      yield* (yield* Plans).change(row?.id ?? '', led, instance.personId, 'draft')
      yield* until(cards(projectId), (all) => all[0]?.plan?.end === 'draft')
      assert.strictEqual((yield* cards(projectId))[0]?.plan?.preset, 'Change')
    }).pipe(Effect.provide(runtimeWith(github, Duration.hours(1))))
  })

  it.live('keep on its card the plan a task was discarded with, held before it began, naming its preset', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(working)
      yield* callTool(coordinator, 'draft_task', { title: 'Explore the roles' })
      yield* until(callTool(coordinator, 'list_models', {}), (said) => said.includes('OpenAI\n- Large'))
      yield* callTool(coordinator, 'propose_plan', {
        task: 'explore-the-roles',
        lead: { agent: 'codex', model: 'large' },
        review: null,
        preset: 'Prototype',
      })
      yield* callTool(coordinator, 'hold_task', { task: 'explore-the-roles' })
      yield* until(cards(projectId), (all) => all[0]?.phase === 'held')
      yield* callTool(coordinator, 'settle_task', { task: 'explore-the-roles', how: 'discard', why: 'one task, not five' })
      const [card] = yield* until(cards(projectId), (all) => all[0]?.discarded === true)
      assert.strictEqual(card?.phase, 'settled')
      assert.strictEqual(card?.plan?.preset, 'Prototype')
      // Its team as planned, not open seats.
      assert.isString(card?.plan?.steps[0]?.agentId)
      assert.isNull(card?.plan?.startsAt)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('end as the project says, unless the person set an ending on one of their own', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(working)
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const policies = yield* Policies
      const plans = yield* Plans
      const latest = () =>
        Effect.map(sql<{ id: string; parameters: string }>`SELECT id, parameters FROM task_plans ORDER BY rowid DESC LIMIT 1`, ([row]) => ({
          id: row?.id ?? '',
          parameters: JSON.parse(row?.parameters ?? '{}'),
        }))
      const planned = (title: string, slug: string, preset: string, small?: boolean) =>
        Effect.gen(function* () {
          yield* knownModels
          yield* callTool(coordinator, 'draft_task', { title })
          yield* callTool(coordinator, 'propose_plan', {
            task: slug,
            lead: { agent: 'codex', model: 'large' },
            review: { agent: 'claude-code' },
            preset,
            ...(small === true ? { small_change: true } : {}),
          })
          const plan = yield* latest()
          yield* plans.hold(plan.id, instance.personId)
          return plan
        })
      // "How a task ends" is a pull request ready for review: the built-in presets follow it.
      yield* policies.set(projectId, { end: 'ready' }, instance.personId)
      assert.strictEqual((yield* planned('Change one', 'change-one', 'Change')).parameters.end, 'ready')
      assert.strictEqual((yield* planned('Small one', 'small-one', 'Small change', true)).parameters.end, 'ready')
      // Another project setting, another ending.
      yield* policies.set(projectId, { end: 'draft' }, instance.personId)
      assert.strictEqual((yield* planned('Change two', 'change-two', 'Change')).parameters.end, 'draft')
      // Picking the preset on a plan card from one that ended otherwise (Prototype ends with its branch) follows it again.
      yield* policies.set(projectId, { end: 'ready' }, instance.personId)
      const picked = yield* planned('Change three', 'change-three', 'Prototype')
      assert.strictEqual(picked.parameters.end, 'none')
      yield* plans.applyPreset(picked.id, 'Change', instance.personId, 'ready')
      assert.strictEqual((yield* latest()).parameters.end, 'ready')
      // An ending the person set on a preset of their own overrides the project's.
      const parts = (yield* presetsIn(projectId)).find((one) => one.id === 'builtin:change')?.parts
      assert.isUndefined(parts?.end)
      yield* savePreset({
        name: 'Always draft',
        parts: { ...(parts as NonNullable<typeof parts>), end: 'draft' },
        projectId: null,
        fromTaskId: null,
        actorId: instance.personId,
      })
      assert.strictEqual((yield* planned('Change four', 'change-four', 'Always draft')).parameters.end, 'draft')
      // Where the ending came from decides what a preset saved from the task holds, whatever the project says by then.
      // Inherited: the project said draft, then ready; the preset follows the project, not the draft the task had.
      yield* policies.set(projectId, { end: 'draft' }, instance.personId)
      const five = yield* planned('Change five', 'change-five', 'Change')
      const taskOf = (planId: string) =>
        Effect.map(sql<{ taskId: string }>`SELECT task_id FROM task_plans WHERE id = ${planId}`, ([row]) => row?.taskId ?? '')
      yield* policies.set(projectId, { end: 'ready' }, instance.personId)
      const inherited = yield* partsOfTask(yield* taskOf(five.id))
      assert.isUndefined(inherited.parts.end)
      yield* savePreset({ name: 'Saved change', parts: inherited.parts, projectId: null, fromTaskId: null, actorId: instance.personId })
      assert.strictEqual((yield* planned('Change six', 'change-six', 'Saved change')).parameters.end, 'ready')
      yield* policies.set(projectId, { end: 'draft' }, instance.personId)
      yield* plans.applyPreset((yield* latest()).id, 'Saved change', instance.personId, 'draft')
      assert.strictEqual((yield* latest()).parameters.end, 'draft')
      // Chosen: the person changes the plan's ending, even to what the project says at that moment; the preset keeps it.
      const seven = yield* planned('Change seven', 'change-seven', 'Change')
      yield* plans.change(seven.id, seven.parameters.steps, instance.personId, 'none')
      yield* plans.change(seven.id, seven.parameters.steps, instance.personId, 'draft')
      yield* policies.set(projectId, { end: 'ready' }, instance.personId)
      const chosen = yield* partsOfTask(yield* taskOf(seven.id))
      assert.strictEqual(chosen.parts.end, 'draft')
      yield* savePreset({ name: 'Chosen draft', parts: chosen.parts, projectId: null, fromTaskId: null, actorId: instance.personId })
      assert.strictEqual((yield* planned('Change eight', 'change-eight', 'Chosen draft')).parameters.end, 'draft')
      // A card that sends the ending it shows with each change chooses nothing.
      const nine = yield* planned('Change nine', 'change-nine', 'Change')
      yield* plans.change(nine.id, nine.parameters.steps, instance.personId, nine.parameters.end)
      assert.isUndefined((yield* partsOfTask(yield* taskOf(nine.id))).parts.end)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

/** The descriptions of the tools a session with this access is given, by name. */
const toolDescriptions = (access: ToolAccess) =>
  Effect.gen(function* () {
    const granted = yield* (yield* ToolServer).grant(access)
    const server = granted.server
    if (server.type !== 'http') return new Map<string, string>()
    return yield* Effect.promise(async () => {
      const client = new Client({ name: 'test', version: '1.0.0' })
      const transport = new StreamableHTTPClientTransport(new URL(server.url), { requestInit: { headers: server.headers } })
      await client.connect(transport as Parameters<typeof client.connect>[0])
      try {
        return new Map((await client.listTools()).tools.map((one) => [one.name, one.description ?? ''] as const))
      } finally {
        await client.close()
      }
    })
  })

describe('what the coordinator and a lead are told of presets', () => {
  const PICKS = [
    'list_presets',
    'Prototype for a prototype or design directions',
    'Small change for a few lines',
    'Chat for a question or a look',
    'Review a PR for a review',
    'Change for the rest',
  ]

  it.live('is to call list_presets and plan from the one that fits, in the coordinator’s brief and in its tools’ descriptions', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { threadId, coordinator } = yield* opened(working)
      const turns = sql<{ prompt: string }>`SELECT prompt FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY requested_at`
      yield* (yield* Coordinator).say({
        envelope: yield* Runtime.envelope('thread.send', { body: 'hello' }),
        threadId,
        body: 'hello',
        disposition: 'after_current',
      })
      const [first] = yield* until(turns, (rows) => rows.length === 1)
      const brief = first?.prompt ?? ''
      for (const words of PICKS) assert.include(brief, words)
      assert.include(brief, 'The person’s own presets count too')
      // A prototype ends with its branch; it may graduate to a change in the same task, or not, and the person decides.
      assert.include(brief, 'A prototype ends with its branch')
      assert.include(brief, 'the same task goes on as a change, never a new task: change_part with preset Change')
      // Either way, in place: a change steps back into prototyping on its own branch and pull request, never by a new task.
      assert.include(brief, 'A task’s shape changes on that task, never by a new one')
      assert.include(brief, 'change_part with preset Prototype makes it a prototype in place')
      assert.include(brief, 'never assume either way')
      assert.include(brief, 'Whenever a task’s scope or shape changes, check whether its title still says what it does now')
      assert.include(brief, 'call rename_task with its id or slug')
      assert.include(brief, 'Keep a title that still fits')

      const tools = yield* toolDescriptions(coordinator)
      for (const words of PICKS) assert.include(tools.get('propose_plan'), words)
      assert.include(tools.get('draft_task'), 'list_presets')
      assert.include(tools.get('draft_task'), 'Prototype for a prototype or design directions')
      assert.include(tools.get('draft_task'), 'Never draft a task to prototype, redesign, build or rework what a task already does')
      assert.include(tools.get('draft_task'), "never to change your own task's shape or approach")
      assert.include(tools.get('list_presets'), 'Prototype is for a prototype or design directions')
      assert.include(tools.get('list_presets'), 'Change for the rest')
      assert.include(tools.get('change_part'), 'Whenever a task’s scope or shape changes')
      assert.include(tools.get('rename_task'), 'An open pull request Althar opened for it takes the new title too')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('is the same for a lead that drafts tasks, with its own tools saying so too', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, coordinator } = yield* opened(working)
      yield* callTool(coordinator, 'start_task', {
        title: 'Look at retries',
        description: 'Look. [lead:finish]',
        lead: { agent: 'claude-code' },
      })
      const [lead] = yield* until(
        sql<{ prompt: string; threadId: string }>`
          SELECT d.prompt, d.thread_id FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
          WHERE t.project_id = ${projectId} AND t.kind = 'task' ORDER BY d.requested_at`,
        (rows) => rows.length > 0,
      )
      const brief = lead?.prompt ?? ''
      for (const words of PICKS) assert.include(brief, words)
      assert.include(brief, 'A prototype ends with its branch')
      assert.include(brief, 'never assume either way')
      assert.include(brief, 'Whenever a task’s scope or shape changes, check whether its title still says what it does now')
      assert.include(brief, 'call rename_task with its id or slug')
      assert.include(brief, 'Keep a title that still fits')
      const tools = yield* toolDescriptions({
        role: 'lead',
        projectId: projectId as never,
        threadId: lead?.threadId ?? '',
        sessionId: 'none',
        taskId: null,
      } as ToolAccess)
      assert.include(tools.get('draft_task'), 'list_presets')
      assert.include(tools.get('propose_plan'), 'Prototype for a prototype or design directions')
      assert.include(tools.get('change_part'), 'Whenever a task’s scope or shape changes')
      assert.include(tools.get('rename_task'), 'An open pull request Althar opened for it takes the new title too')
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})
