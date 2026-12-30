import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../src/connections/connections'
import { Coordinator } from '../../src/coordinator/coordinator'
import { Instance } from '../../src/store/instance/instance'
import { Plans } from '../../src/workflow/plans/plans'
import { place } from '../../src/workspace/worktrees/local'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import { Runs } from '../../src/workflow/runs/runs'
import { Sessions } from '../../src/sessions/sessions'
import { PlanParameters } from '../../src/store/plans/parameters'
import * as Runtime from '../../src/runtime'
import { Tasks } from '../../src/workflow/tasks/tasks'
import type { ToolAccess } from '../../src/agents/tools/toolServer'
import { knownModels } from '../support/knownModels'
import { callTool, fakeConnectors, HOST, hosted, items, notices, repository, runtime, turns, turnsFor, until } from '../support/support'

const opened = (path: string) =>
  Effect.gen(function* () {
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path })
    const coordinator: ToolAccess = {
      role: 'coordinator',
      projectId: project.projectId,
      threadId: yield* (yield* Coordinator).thread(project.projectId),
      sessionId: 'coordinator-session',
      taskId: null,
    }
    return { projectId: project.projectId as ProjectId, coordinator }
  })

const create = (projectId: ProjectId, title: string) =>
  Effect.gen(function* () {
    const created = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId,
      title,
      draft: true,
    })
    const lead: ToolAccess = {
      role: 'lead',
      projectId,
      threadId: created.threadId,
      sessionId: 'lead-session',
      taskId: created.taskId,
    }
    return { ...created, lead }
  })

const withQueries = (...args: Parameters<typeof runtime>) => Queries.layer.pipe(Layer.provideMerge(runtime(...args)))

describe('coordinator planning at the task boundary', () => {
  it.live('changes the team and ending of a named prototype while preserving its existing plan', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
      const { projectId } = yield* opened(working)
      const { lead, taskId } = yield* create(projectId, 'Retry checkout')
      const change = (title: string, review: { agent: string } | null, output: 'draft' | 'ready') =>
        callTool(lead, 'make_it_a_change', { title, output, review })

      assert.include(yield* change('', null, 'draft'), 'Give it a title')
      assert.include(yield* change('x'.repeat(61), null, 'draft'), 'That title is 61 characters')
      assert.include(yield* change('Retry checkout', null, 'draft'), 'no lead in its plan')
      const planId = yield* (yield* Plans).propose({
        projectId,
        taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        end: null,
        held: true,
      })
      const plan = Effect.gen(function* () {
        const [row] = yield* sql<{ parameters: string; startsAt: string | null }>`
          SELECT parameters, starts_at FROM task_plans WHERE id = ${planId}`
        return {
          startsAt: row?.startsAt,
          parameters: yield* Schema.decodeUnknownEffect(Schema.fromJsonString(PlanParameters))(row?.parameters ?? ''),
        }
      })

      assert.include(yield* change('Retry checkout', null, 'ready'), 'Ship opens its pull request')
      const ready = yield* plan
      assert.strictEqual(ready.parameters.end, 'ready')
      assert.deepEqual(
        ready.parameters.steps.map(({ key, agentId }) => [key, agentId]),
        [['implement', 'codex']],
      )
      assert.isNull(ready.startsAt)

      assert.include(
        yield* change('Retry failed checkouts', { agent: 'claude-code' }, 'draft'),
        'Ship runs its review, then opens its pull request',
      )
      const draft = yield* plan
      assert.strictEqual(draft.parameters.end, 'draft')
      assert.deepEqual(
        draft.parameters.steps.map(({ key, agentId }) => [key, agentId]),
        [
          ['implement', 'codex'],
          ['review', 'claude-code'],
        ],
      )
      assert.isNull(draft.startsAt)
      const [record] = yield* sql<{ slug: string; title: string }>`SELECT slug, title FROM tasks WHERE id = ${taskId}`
      assert.deepEqual(record, { slug: 'retry-checkout', title: 'Retry failed checkouts' })
    }).pipe(Effect.provide(withQueries(':memory:', {}, { connectors: fakeConnectors({ github }) })))
  })

  it.live('allows a lead to plan only its own drafts and keeps a proposed plan when a preset was misspelled', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, coordinator } = yield* opened(repository())
      const parent = yield* create(projectId, 'Parent task')
      const other = yield* create(projectId, 'Other task')
      const args = { task: 'other-task', lead: { agent: 'codex' } }
      assert.include(yield* callTool(parent.lead, 'propose_plan', args), "isn't a task you drafted")
      assert.deepEqual(yield* sql`SELECT id FROM task_plans WHERE task_id = ${other.taskId}`, [])
      assert.include(
        yield* callTool(coordinator, 'propose_plan', { ...args, preset: 'This does not exist' }),
        'The plan is proposed as you gave it',
      )
      const [plan] = yield* sql<{ state: string }>`SELECT state FROM task_plans WHERE task_id = ${other.taskId}`
      assert.strictEqual(plan?.state, 'proposed')
      assert.include(yield* callTool(coordinator, 'list_tasks'), 'Other task (planned)')
    }).pipe(Effect.provide(withQueries(':memory:', {}, { countdown: Duration.minutes(10) }))),
  )

  it.live('never starts with start_task a task the person holds, planned or not', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { personId } = yield* Instance
      const { coordinator } = yield* opened(repository())
      const start = (title: string) => callTool(coordinator, 'start_task', { title, description: 'Look.', lead: { agent: 'codex' } })
      const plan = (task: string) => callTool(coordinator, 'propose_plan', { task, lead: { agent: 'codex' }, review: null })
      yield* callTool(coordinator, 'draft_task', { title: 'Shape it' })
      yield* plan('shape-it')
      const [planned] = yield* sql<{ id: string }>`SELECT id FROM task_plans`
      yield* (yield* Plans).hold(planned?.id ?? '', personId)
      assert.include(yield* start('Shape it'), 'shape-it has a plan that is held, so nothing changed')
      // Held as it was drafted, before any plan of it: the plan proposed for it comes held.
      yield* callTool(coordinator, 'draft_task', { title: 'Look it over' })
      const [draft] = yield* sql<{ id: string }>`SELECT id FROM tasks WHERE title = 'Look it over'`
      yield* (yield* Coordinator).holdDraft(coordinator.threadId, `task:${draft?.id}`, personId, draft?.id)
      assert.include(yield* start('Look it over'), "The person holds look-it-over, so it isn't started")
      assert.include(yield* plan('look-it-over'), 'it starts when they start it from its card')
      assert.deepStrictEqual(yield* sql`SELECT state, starts_at FROM task_plans ORDER BY rowid`, [
        { state: 'proposed', startsAt: null },
        { state: 'proposed', startsAt: null },
      ])
      assert.deepStrictEqual(yield* sql`SELECT DISTINCT state FROM tasks`, [{ state: 'draft' }])
    }).pipe(Effect.provide(withQueries(':memory:', {}, { countdown: Duration.minutes(10) }))),
  )

  it.live('makes no plan for a task that is discarded or done, and says which it is', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, coordinator } = yield* opened(repository())
      const plan = (task: string) => callTool(coordinator, 'propose_plan', { task, lead: { agent: 'codex' }, review: null })
      for (const [title, state, how] of [
        ['Drop it', 'abandoned', 'drop-it is discarded'],
        ['End it', 'done', 'end-it is done'],
      ] as const) {
        const { taskId } = yield* create(projectId, title)
        yield* sql`UPDATE tasks SET state = ${state} WHERE id = ${taskId}`
        const said = yield* plan(title.toLowerCase().replaceAll(' ', '-'))
        assert.include(said, `${how}, so there is no plan to make for it.`)
        assert.notInclude(said, 'has started already')
      }
      assert.deepStrictEqual(yield* sql`SELECT id FROM task_plans`, [])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('has a small change’s preset in its plan from the moment it is proposed, as it starts at once', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, coordinator } = yield* opened(repository())
      yield* knownModels
      const planned = (title: string, slug: string, preset: string) =>
        Effect.gen(function* () {
          const { taskId } = yield* create(projectId, title)
          const said = yield* callTool(coordinator, 'propose_plan', {
            task: slug,
            lead: { agent: 'codex' },
            review: { agent: 'claude-code' },
            small_change: true,
            preset,
          })
          const events = yield* sql<{ type: string; payload: string }>`
            SELECT e.type, e.payload FROM record_events e JOIN task_plans p ON p.id = e.aggregate_id
            WHERE p.task_id = ${taskId} ORDER BY e.sequence LIMIT 2`
          const [plan] = yield* sql<{ parameters: string; proposedAt: string }>`
            SELECT parameters, proposed_at FROM task_plans WHERE task_id = ${taskId}`
          // When it starts, as it was proposed: one that starts at once may have started by now, and says no time.
          const { startsAt } = JSON.parse(events[0]?.payload ?? '{}') as { startsAt?: string }
          return { said, events, parameters: JSON.parse(plan?.parameters ?? '{}'), atOnce: startsAt === plan?.proposedAt }
        })
      const prototype = yield* planned('Sketch it', 'sketch-it', 'prototype')
      assert.include(prototype.said, 'as a small change:  As Prototype.')
      assert.deepInclude(prototype.parameters, { preset: 'Prototype', smallChange: false, end: 'none' })
      assert.isTrue(prototype.atOnce)
      // Proposed with it: nothing of the plan changed after.
      const [proposed, next] = prototype.events
      assert.strictEqual(proposed?.type, 'task_plan.proposed')
      assert.deepStrictEqual(JSON.parse(proposed?.payload ?? '{}').steps, prototype.parameters.steps)
      assert.notStrictEqual(next?.type, 'task_plan.changed')
      // With no such preset, it isn't started before that is put right.
      const misspelt = yield* planned('Draw it', 'draw-it', 'Protoype')
      assert.include(misspelt.said, "there's no preset “Protoype”")
      assert.isFalse(misspelt.atOnce)
    }).pipe(Effect.provide(withQueries(':memory:', {}, { countdown: Duration.minutes(10) }))),
  )

  it.live('keeps a multi-blocker plan waiting and tells the coordinator which requested dependency was refused', () =>
    Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(repository())
      yield* create(projectId, 'First blocker')
      yield* create(projectId, 'Second blocker')
      const planned = yield* create(projectId, 'Wait for both')
      const said = yield* callTool(coordinator, 'propose_plan', {
        task: 'wait-for-both',
        lead: { agent: 'codex' },
        waits_for: ['first-blocker', 'wait-for-both', 'second-blocker'],
      })
      assert.include(said, "It doesn't wait for wait-for-both")
      assert.include(said, 'and starts once they have merged')
      const sql = yield* SqlClient.SqlClient
      const [plan] = yield* sql<{ state: string }>`SELECT state FROM task_plans WHERE task_id = ${planned.taskId}`
      assert.strictEqual(plan?.state, 'proposed')
    }).pipe(Effect.provide(withQueries(':memory:', {}, { countdown: Duration.minutes(10) }))),
  )

  it.live('refuses an empty artifact title and records a retried artifact start only once', () =>
    Effect.gen(function* () {
      const { coordinator } = yield* opened(repository())
      const sql = yield* SqlClient.SqlClient
      const { access, turn } = yield* turnsFor(coordinator)
      yield* turn('Make a checkout status drawing.')
      const [origin] = yield* turns(coordinator.threadId)
      const asked = {
        title: '   ',
        request: 'Draw a table of checkout statuses. [lead:finish]',
        lead: { agent: 'codex', reason: 'A quick sketch' },
      }
      assert.include(yield* callTool(access, 'start_artifact', asked), 'Give the artifact a title')
      assert.isEmpty(yield* sql`SELECT id FROM tasks`)
      assert.include(
        yield* callTool(access, 'start_artifact', { ...asked, title: 'Checkout statuses' }),
        'Started the artifact Checkout statuses',
      )
      assert.include(yield* callTool(access, 'start_artifact', { ...asked, title: '  Checkout statuses  ' }), 'is being drawn already')
      const [artifact, ...other] = (yield* items(coordinator.threadId)).filter((item) => item.kind === 'artifact')
      assert.isEmpty(other)
      assert.isDefined(artifact)
      assert.strictEqual(artifact?.content.title, 'Checkout statuses')
      const chatThread = artifact?.content.threadId
      if (typeof chatThread !== 'string') return assert.fail('The artifact item has no chat.')
      const [originOfArtifact] = yield* sql<{ deliveryId: string | null }>`SELECT delivery_id FROM thread_items WHERE kind = 'artifact'`
      assert.strictEqual(originOfArtifact?.deliveryId, origin?.id)
      yield* until(turns(chatThread), (all) => all[0]?.state === 'completed')
    }).pipe(Effect.provide(withQueries())),
  )
})

describe('coordinator tools that route a task or tracker request', () => {
  it.live('names what blocks a quick task asking for the person’s checkout and records only one task on retry', () => {
    const path = repository()
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(path)
      const sql = yield* SqlClient.SqlClient
      const lead = { agent: 'codex' }
      const createLocal = (title: string) => callTool(coordinator, 'start_task', { title, works_in: 'local', lead })
      const owner = yield* create(projectId, 'Own the checkout')
      assert.deepEqual(yield* place(owner.taskId, 'checkout'), { kind: 'ready' })
      const occupied = yield* createLocal('Use that checkout')
      assert.include(occupied, 'waits for Own the checkout')
      assert.include(occupied, 'Its lead starts by itself once that is settled')
      assert.include(yield* createLocal('Use that checkout'), 'has started already')
      assert.deepEqual(yield* sql<{ n: number }>`SELECT count(*) AS n FROM tasks WHERE title = 'Use that checkout'`, [{ n: 1 }])
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('leaves the person’s edits intact when a quick Local task is waiting for checkout permission', () => {
    const path = repository()
    const readme = join(path, 'README.md')
    writeFileSync(readme, '# The person’s unsaved checkout\n')
    return Effect.gen(function* () {
      const { coordinator } = yield* opened(path)
      const asked = { title: 'Try Local', works_in: 'local', lead: { agent: 'codex' } }
      const said = yield* callTool(coordinator, 'start_task', asked)
      assert.include(said, 'Althar asks the person about their checkout first')
      const sql = yield* SqlClient.SqlClient
      const [attention] = yield* sql<{ n: number }>`
        SELECT count(*) AS n FROM attention_requests WHERE kind = 'checkout' AND state = 'open'`
      assert.strictEqual(attention?.n, 1)
      const [taskRow] = yield* sql<{ threadId: string }>`
        SELECT t.id AS thread_id FROM threads t JOIN tasks k ON k.id = t.task_id WHERE k.title = ${asked.title}`
      assert.isEmpty(yield* turns(taskRow?.threadId ?? ''))
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('holds a quick Local task cleared at its checkout card, Up next on the board, rather than throwing it away (DEV-322)', () => {
    const path = repository()
    const readme = join(path, 'README.md')
    writeFileSync(readme, '# The person’s unsaved checkout\n')
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(path)
      const sql = yield* SqlClient.SqlClient
      yield* callTool(coordinator, 'start_task', { title: 'Fast-forward dev', works_in: 'local', lead: { agent: 'codex' } })
      const [task] = yield* sql<{ id: string; threadId: string }>`
        SELECT k.id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE k.title = 'Fast-forward dev' AND k.shelf = 'scratch'`
      const taskId = task?.id ?? ''
      const asks = sql<{ state: string }>`SELECT state FROM attention_requests WHERE task_id = ${taskId} AND kind = 'checkout'`
      assert.deepStrictEqual(yield* asks, [{ state: 'open' }])

      // Its pill's ×, its card unanswered: it isn't settled, but held, off Scratch and Up next on the board, its card withdrawn.
      const envelope = yield* Runtime.envelope('task.mark_done', { taskId })
      assert.isFalse(yield* (yield* Tasks).markDone({ envelope, taskId, clear: true }))
      const [after] = yield* sql<{ state: string; shelf: string | null }>`SELECT state, shelf FROM tasks WHERE id = ${taskId}`
      assert.notInclude(['done', 'abandoned'], after?.state)
      assert.isNull(after?.shelf)
      assert.deepStrictEqual(yield* asks, [{ state: 'withdrawn' }])
      const board = yield* Effect.orDie((yield* Queries).board(projectId))
      const card = board.tasks.find((one) => one.taskId === taskId)
      assert.deepInclude(card, { phase: 'held' })
      const said = yield* notices(task?.threadId ?? '')
      assert.deepInclude(said.at(-1), { title: 'Held, Up next on the board', description: 'It starts when you start it.' })
      // The person's checkout is as they left it, and nothing of the task began.
      assert.strictEqual(readFileSync(readme, 'utf8'), '# The person’s unsaved checkout\n')
      assert.isEmpty(yield* turns(task?.threadId ?? ''))
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('holds a quick Local task cleared while git won’t switch over the person’s untracked file, rather than settling it', () => {
    const path = repository()
    // The person's branch has no README.md, and they keep one of their own there, untracked: main's would overwrite it.
    execFileSync('git', ['switch', '-q', '-c', 'mine'], { cwd: path })
    execFileSync('git', ['rm', '-q', 'README.md'], { cwd: path })
    execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-q', '-m', 'No README'], { cwd: path })
    writeFileSync(join(path, 'README.md'), '# My own notes\n')
    return Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(path)
      const sql = yield* SqlClient.SqlClient
      yield* callTool(coordinator, 'start_task', { title: 'Fast-forward dev', works_in: 'local', lead: { agent: 'codex' } })
      const [task] = yield* sql<{ id: string; threadId: string }>`
        SELECT k.id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE k.title = 'Fast-forward dev' AND k.shelf = 'scratch'`
      const taskId = task?.id ?? ''
      const [call] = yield* sql<{
        id: string
      }>`SELECT id FROM attention_requests WHERE task_id = ${taskId} AND kind = 'checkout' AND state = 'open'`
      yield* (yield* Runs).answerCheckout({
        envelope: yield* Runtime.envelope('attention.answer_checkout', {}),
        attentionId: call?.id ?? '',
        answer: 'switch',
      })
      // Switching would overwrite their README.md: it waits for it to be moved, never failing to start.
      const card = () =>
        Effect.map(Effect.orDie(Effect.flatMap(Queries, (queries) => queries.board(projectId))), (board) =>
          board.tasks.find((one) => one.taskId === taskId),
        )
      const waiting = yield* until(card(), (one) => one?.waitsForCheckout != null, 'it waits for the file')
      assert.deepInclude(waiting?.waitsForCheckout, { why: 'changes', overwrites: ['README.md'] })

      // Its pill's ×: held, Up next on the board, as one waiting on its card is.
      const envelope = yield* Runtime.envelope('task.mark_done', { taskId })
      assert.isFalse(yield* (yield* Tasks).markDone({ envelope, taskId, clear: true }))
      const [after] = yield* sql<{ state: string; shelf: string | null }>`SELECT state, shelf FROM tasks WHERE id = ${taskId}`
      assert.notInclude(['done', 'abandoned'], after?.state)
      assert.isNull(after?.shelf)
      assert.deepInclude(yield* card(), { phase: 'held' })
      assert.strictEqual(readFileSync(join(path, 'README.md'), 'utf8'), '# My own notes\n')
      assert.isEmpty(yield* turns(task?.threadId ?? ''))
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('tells the coordinator a quick Local task waits on the person’s answer about their branch', () => {
    const path = repository()
    return Effect.gen(function* () {
      const { coordinator } = yield* opened(path)
      yield* Effect.sync(() => execFileSync('git', ['switch', '-q', '-c', 'feature/onboarding'], { cwd: path }))
      yield* callTool(coordinator, 'start_task', { title: 'Try Local', works_in: 'local', lead: { agent: 'codex' } })
      assert.match(
        yield* callTool(coordinator, 'read_task', { task: 'try-local' }),
        /It hasn't started: .+'s checkout is on feature\/onboarding, a branch of the person's, and its card asks them whether to switch it/,
      )
    }).pipe(Effect.provide(withQueries()))
  })

  it.live('keeps each tracker page and its filters when asking to continue a limited issue search', () => {
    const linear = makeFakeService({ product: 'linear' })
    linear.addContainer({ id: 'team-1', key: 'MER', name: 'Meridian' })
    linear.addIssue({ ref: 'MER-3', title: 'Checkout recovery', assigned: false })
    linear.addIssue({ ref: 'MER-4', title: 'Checkout review', assigned: false })
    return Effect.gen(function* () {
      const instance = yield* Instance
      yield* (yield* Connections).connectToken({ product: 'linear', token: 't', actorId: instance.personId })
      const { coordinator } = yield* opened(repository())
      const find = (args: Record<string, unknown>) => callTool(coordinator, 'find_issues', args)
      assert.include(yield* find({ cursor: 'page-2' }), 'isn’t one find_issues gave')
      assert.include(yield* find({ updated_since: 'tomorrow-ish' }), 'isn’t a day or a moment')
      assert.include(yield* find({ unassigned: true, assignee: 'dana' }), 'not both')
      const query = { text: 'Checkout', unassigned: true, limit: 1 }
      const first = yield* find(query)
      assert.include(first, 'MER-4')
      assert.notInclude(first, 'MER-3')
      const cursor = first.match(/cursor "([^"]+)"/)?.[1] ?? assert.fail('Expected a continuation cursor.')
      const second = yield* find({ ...query, cursor })
      assert.include(second, 'MER-3')
      assert.notInclude(second, 'MER-4')
    }).pipe(Effect.provide(withQueries(':memory:', {}, { connectors: fakeConnectors({ linear }) })))
  })

  it.live('keeps named issue parts together while rejecting a task draft that names a missing issue', () => {
    const linear = makeFakeService({ product: 'linear' })
    linear.addContainer({ id: 'team-1', key: 'MER', name: 'Meridian' })
    for (const i of [3, 4, 5]) linear.addIssue({ ref: `MER-${i}`, title: `Checkout concern ${i}` })
    return Effect.gen(function* () {
      const instance = yield* Instance
      yield* (yield* Connections).connectToken({ product: 'linear', token: 't', actorId: instance.personId })
      const { coordinator } = yield* opened(repository())
      const sql = yield* SqlClient.SqlClient
      assert.include(yield* callTool(coordinator, 'draft_task', { title: 'Unknown issue', issue: 'MER-99' }), "Althar can't read MER-99")
      assert.isEmpty(yield* sql`SELECT id FROM tasks`)
      const said = yield* callTool(coordinator, 'draft_task', {
        title: 'Review checkout recovery',
        issues: [
          { issue: 'MER-3', part_of: true },
          { issue: 'MER-4', part_of: true },
          { issue: 'MER-5', part_of: true },
          { issue: 'MER-3', part_of: true },
        ],
      })
      assert.include(said, 'part of MER-3, MER-4 and MER-5')
      assert.deepEqual(yield* sql<{ key: string; partOf: number }>`SELECT key, part_of FROM external_links ORDER BY rowid`, [
        { key: 'MER-3', partOf: 1 },
        { key: 'MER-4', partOf: 1 },
        { key: 'MER-5', partOf: 1 },
      ])
    }).pipe(Effect.provide(withQueries(':memory:', {}, { connectors: fakeConnectors({ linear }) })))
  })

  it.live('does not offer a review to a task that has yet to start, then offers the exact reviewer the coordinator picked', () =>
    Effect.gen(function* () {
      const { projectId, coordinator } = yield* opened(repository())
      const openedTask = yield* create(projectId, 'Harden the prototype')
      assert.include(yield* callTool(openedTask.lead, 'offer_review', {}), "plan hasn't started")
      assert.include(yield* callTool(coordinator, 'change_lead', { task: openedTask.taskId, review: null }), 'no plan yet')
      const instance = yield* Instance
      const planId = yield* (yield* Plans).propose({
        projectId,
        taskId: openedTask.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        end: null,
        held: true,
      })
      assert.include(yield* callTool(openedTask.lead, 'offer_review', {}), "plan hasn't started")
      assert.include(yield* callTool(openedTask.lead, 'change_lead', { review: null }), 'has that team already')
      yield* (yield* Plans).start(planId, instance.personId)
      yield* until((yield* Sessions).running(openedTask.threadId), (one) => one._tag === 'Some')
      const said = yield* callTool(coordinator, 'offer_review', {
        task: openedTask.taskId,
        review: { agent: 'claude-code', model: 'large', effort: 'high' },
      })
      assert.include(said, 'Nothing is added until the person adds it')
      const [offer] = (yield* items(coordinator.threadId)).filter((item) => item.content.offer !== undefined)
      assert.deepInclude(offer?.content.offer, { agentId: 'claude-code', model: 'large', effort: 'high' })
    }).pipe(Effect.provide(withQueries())),
  )
})
