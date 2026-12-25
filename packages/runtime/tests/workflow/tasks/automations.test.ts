import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { AutomationCard, AutomationDefinition, HeardAutomationCard } from '@althar/contracts'
import { ConnectorFailed } from '@althar/connectors'
import { makeFakeService } from '@althar/connectors/testing'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Array as Arr, Clock, Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Accounts } from '../../../src/agents/accounts/accounts'
import { AutomationRefused, Automations, OPEN_AT_ONCE, REVIEWS_A_RUN, RUNS_A_DAY } from '../../../src/workflow/tasks/automations'
import type { AutomationOptions } from '../../../src/store/instance/config'
import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Limits } from '../../../src/agents/accounts/limits'
import { Plans } from '../../../src/workflow/plans/plans'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { timestamp } from '../../../src/store/records/records'
import { Reviews } from '../../../src/workflow/reviews/reviews'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, fakeConnectors, HOST, hosted, repository, runtime, tick, turns, until } from '../../support/support'

/*
 * Automations (docs/plans/automations.md): work that starts by itself on a
 * schedule, on this computer. Each slot runs once, as an ordinary task; one the
 * computer slept through runs once on waking, within its window, or is missed;
 * one that can't start now is skipped and says why; three failures in a row
 * pause it. The clock here is the test's, in London.
 */

const LONDON = 'Europe/London'

/**
 * A clock the test moves, which the runtime reads (`on`): real time, put forward to where the test sets it, so what the
 * runtime waits for meanwhile still comes. The automations read by it are looked at often, with no wait after waking and
 * no stagger.
 */
const clockAt = (iso: string) => {
  let ahead = Date.parse(iso) - Date.now()
  const now = () => Date.now() + ahead
  const layer = Layer.effect(
    Clock.Clock,
    Clock.clockWith((live) =>
      Effect.succeed<Clock.Clock>({
        currentTimeMillisUnsafe: now,
        currentTimeMillis: Effect.sync(now),
        currentTimeNanosUnsafe: () => BigInt(now()) * 1_000_000n,
        currentTimeNanos: Effect.sync(() => BigInt(now()) * 1_000_000n),
        monotonicTimeNanosUnsafe: () => live.monotonicTimeNanosUnsafe(),
        monotonicTimeNanos: live.monotonicTimeNanos,
        sleep: (duration) => live.sleep(duration),
      }),
    ),
  )
  const options: AutomationOptions = {
    zone: () => LONDON,
    tick: Duration.millis(100),
    settle: Duration.zero,
    stagger: false,
  }
  return {
    now,
    options,
    set: (to: string) => void (ahead = Date.parse(to) - Date.now()),
    /** The runtime, and the test, on this clock. */
    on: <A, E, R>(runtime: Layer.Layer<A, E, R>) => runtime.pipe(Layer.provideMerge(layer)),
  }
}

/** Release notes every weekday at 9:00: a report, nothing outside this computer. */
const NOTES: AutomationDefinition = {
  name: 'Release notes',
  prompt: 'Write release notes from what merged this week. [lead:finish] [lead:terse]',
  schedule: { every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' },
  zone: LONDON,
  lead: { agentId: 'codex', model: null },
  work: { kind: 'task', review: null, end: null },
  allowEverything: true,
  minutes: 45,
  late: 'once',
}

/** Every morning at 9:00, a review of each new pull request, on an agent held to reading. */
const REVIEW: AutomationDefinition = {
  ...NOTES,
  name: 'Morning review',
  prompt: 'Review the new pull requests.',
  lead: { agentId: 'claude-code', model: null },
  work: { kind: 'review' },
}

/** A repository on a fake code host, with one pull request by a teammate, #1, whose head is there to review. */
const withOneToReview = (product: 'github' | 'gitlab' | 'bitbucket_cloud' | 'bitbucket_dc' = 'github') => {
  const at = hosted()
  const github = makeFakeService({ product, pushUrl: () => at.bare })
  github.addRepository(['meridian', 'api'])
  const git = (...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=Nine', '-c', 'user.email=nine@althar.test', ...args], { cwd: at.working })
      .toString()
      .trim()
  /** Another pull request by the teammate, its head there to review too. */
  const byTeammate = (title: string, file: string, text: string, reviewers?: ReadonlyArray<string>, draft?: boolean) => {
    git('checkout', '-q', '--detach', 'main')
    writeFileSync(join(at.working, file), text)
    git('add', '.')
    git('commit', '-q', '-m', title)
    const head = git('rev-parse', 'HEAD')
    git('checkout', '-q', 'main')
    const opened = github.addPullRequest({
      path: ['meridian', 'api'],
      title,
      author: 'ninemate',
      body: '',
      headSha: head,
      ...(reviewers === undefined ? {} : { reviewers }),
      ...(draft === undefined ? {} : { draft }),
    })
    const ref = {
      github: `refs/pull/${opened.number}/head`,
      gitlab: `refs/merge-requests/${opened.number}/head`,
      bitbucket_cloud: `refs/heads/${opened.source}`,
      bitbucket_dc: `refs/pull-requests/${opened.number}/from`,
    }[product]
    git('push', '-q', at.bare, `${head}:${ref}`)
    return opened
  }
  /** The teammate pushes another commit to their pull request: its new head. */
  const pushOn = (number: number, file: string, text: string) => {
    const ref = `refs/pull/${number}/head`
    git('fetch', '-q', at.bare, ref)
    git('checkout', '-q', '--detach', 'FETCH_HEAD')
    writeFileSync(join(at.working, file), text)
    git('add', '.')
    git('commit', '-q', '-m', `More on ${number}`)
    const head = git('rev-parse', 'HEAD')
    git('checkout', '-q', 'main')
    git('push', '-q', at.bare, `${head}:${ref}`)
    return github.pushTo(number, head)
  }
  const first = byTeammate('Send back', 'send.ts', 'export const sendBack = () => 1\n')
  return { at, github, byTeammate, pushOn, first }
}

/** The project on that repository, with GitHub connected. */
const openedOn = (working: string) =>
  Effect.gen(function* () {
    const instance = yield* Instance
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const projects = yield* Projects
    return (yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })).projectId as ProjectId
  })

const opened = Effect.gen(function* () {
  const projects = yield* Projects
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  return project.projectId as ProjectId
})

const occurrencesOf = (automationId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{
      cause: string
      slot: string
      subject: string
      subjectTitle: string | null
      state: string
      reason: string | null
      taskId: string | null
    }>`
      SELECT cause, slot, subject, subject_title, state, reason, task_id FROM automation_occurrences
      WHERE automation_id = ${automationId} ORDER BY fired_at, rowid`
  })

/** Once a run's task has its lead at work: a session on its thread. */
const leadStarted = (taskId: string) =>
  until(
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql<{ state: string }>`
        SELECT s.state FROM provider_sessions s JOIN threads h ON h.id = s.thread_id WHERE h.task_id = ${taskId} AND h.kind = 'task'`,
    ),
    (sessions) => sessions.length > 0,
  )

const automationRow = (automationId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ state: string; pausedBy: string | null; pauseReason: string | null; definition: number }>`
      SELECT state, paused_by, pause_reason, definition FROM automations WHERE id = ${automationId}`
    return row
  })

/** Its fake host, counting the listings its looks make: of pull requests, and of issues. */
const counted = (github: ReturnType<typeof withOneToReview>['github']) => {
  let lists = 0
  return {
    github: {
      ...github,
      listChanges: (...args: Parameters<typeof github.listChanges>) => {
        lists += 1
        return github.listChanges(...args)
      },
      find: (...args: Parameters<typeof github.find>) => {
        lists += 1
        return github.find(...args)
      },
    },
    looks: Effect.sync(() => lists),
  }
}

/** Two more listings began: the look after this moment is over, whatever it did. */
const lookedAgain = (looks: Effect.Effect<number>) => Effect.flatMap(looks, (now) => until(looks, (n) => n >= now + 2))

/** What an automation that runs on an event has seen, by its subjects' keys. */
const openBefore = (automationId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ subject: string }>`SELECT subject FROM automation_seen WHERE automation_id = ${automationId} ORDER BY subject`,
  )

describe('automations', () => {
  it.live('report a blocked run as needing the person, keeping its original model when future runs are changed', () =>
    Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const automationId = yield* automations.make({
        projectId,
        definition: { ...NOTES, lead: { agentId: 'claude-code', model: 'claude-fable-5-1' } },
        on: true,
        actorId: instance.personId,
      })
      yield* automations.runNow(automationId, instance.personId)
      const [waiting] = yield* until(
        Effect.map(automations.read(automationId), (view) => view.runs),
        (runs) => runs[0]?.task?.needsYou === true,
      )
      assert.strictEqual(waiting?.state, 'running')
      // Editing the automation changes future tasks, while this task still needs its original startup failure resolved.
      yield* automations.change(automationId, NOTES, instance.personId)
      const changed = yield* automations.read(automationId)
      assert.deepStrictEqual(changed.definition.lead, NOTES.lead)
      assert.isTrue(changed.latest[0]?.task?.needsYou)
      assert.strictEqual((yield* automations.list(projectId))[0]?.latest[0]?.task?.needsYou, true)
      yield* sql`UPDATE attention_requests SET state = 'answered' WHERE task_id = ${waiting?.task?.id} AND state = 'open'`
      assert.isFalse((yield* automations.read(automationId)).runs[0]?.task?.needsYou)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('fire a slot once at its time, as a task that says when it was due, which made something once it is done', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
      // Before its time, nothing.
      yield* Effect.sleep('300 millis')
      assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
      assert.strictEqual((yield* automations.read(automationId)).nextAt, '2026-10-21T08:00:00.000Z')

      clock.set('2026-10-21T08:00:05Z')
      const [ran] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'made')
      assert.deepInclude(ran, { cause: 'schedule', slot: '2026-10-21T09:00', subject: '' })
      const [task] = yield* sql<{ title: string; description: string; request: string }>`
        SELECT title, description, request FROM tasks WHERE id = ${ran?.taskId ?? ''}`
      assert.strictEqual(task?.title, 'Release notes, 21 Oct')
      assert.include(task?.description, 'This is a run of the automation “Release notes”, which runs every weekday at 9:00')
      assert.include(task?.description, 'It was due at 9:00.')
      assert.strictEqual(task?.request, NOTES.prompt)
      // Looked at again, the slot has its one occurrence.
      yield* Effect.sleep('400 millis')
      assert.strictEqual((yield* occurrencesOf(automationId)).length, 1)
      const view = yield* automations.read(automationId)
      assert.strictEqual(view.nextAt, '2026-10-22T08:00:00.000Z')
      assert.deepInclude(view.runs[0], { state: 'made', cause: 'schedule' })
      assert.strictEqual(view.runs[0]?.task?.title, 'Release notes, 21 Oct')
      // Its task's card says which automation it came from.
      const queries = yield* Queries
      const card = (yield* queries.board(projectId)).tasks.find((one) => one.taskId === ran?.taskId)
      assert.deepStrictEqual(card?.automation, { id: automationId, name: 'Release notes' })
    }).pipe(Effect.provide(clock.on(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { automations: clock.options }))))))
  })

  it.live('run a slot the computer slept through once on waking, within its window, and miss one past it; never every slot', () => {
    const clock = clockAt('2026-10-20T07:00:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
      // Asleep from Tuesday 8:00 to Wednesday 13:00: Wednesday's 9:00 runs once, Tuesday's never.
      clock.set('2026-10-21T12:00:00Z')
      const [ran] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'made')
      assert.strictEqual(ran?.slot, '2026-10-21T09:00')
      const [task] = yield* sql<{ description: string }>`SELECT description FROM tasks WHERE id = ${ran?.taskId ?? ''}`
      assert.include(task?.description, 'It was due at 9:00; it is 13:00, since the computer was asleep or Althar was closed.')
      // Asleep until Thursday 21:30: Thursday's 9:00 is past its window, so it is missed, and says so.
      clock.set('2026-10-22T20:30:00Z')
      const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2)
      assert.deepInclude(rows[1], {
        slot: '2026-10-22T09:00',
        state: 'missed',
        reason: 'Missed 9:00.',
        taskId: null,
      })
      // One that skips what the computer slept through skips it.
      yield* automations.change(automationId, { ...NOTES, late: 'skip' }, instance.personId)
      clock.set('2026-10-23T09:30:00Z')
      const later = yield* until(occurrencesOf(automationId), (all) => all.length === 3)
      assert.deepInclude(later[2], { slot: '2026-10-23T09:00', state: 'missed' })
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('run once on their date and time, then are finished and never fire again; Run now still runs them', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    const once: AutomationDefinition = { ...NOTES, schedule: { every: 'once', at: '2026-10-21T09:00' } }
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: once, on: true, actorId })
      yield* tick('Automations.clock')
      assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
      assert.strictEqual((yield* automations.read(automationId)).nextAt, '2026-10-21T08:00:00.000Z')

      clock.set('2026-10-21T08:00:05Z')
      const [ran] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'made')
      assert.deepInclude(ran, { cause: 'schedule', slot: '2026-10-21T09:00' })
      const [task] = yield* sql<{ description: string }>`SELECT description FROM tasks WHERE id = ${ran?.taskId ?? ''}`
      assert.include(task?.description, 'which runs once, on Wednesday 21 October at 9:00')
      assert.deepInclude(yield* automationRow(automationId), { state: 'finished', pausedBy: null })
      // A client reads it as paused by nobody, saying it is finished, with its run.
      const view = yield* automations.read(automationId)
      assert.deepInclude(view, { state: 'paused', finished: true, pausedBy: null, nextAt: null })
      assert.strictEqual(view.runs.length, 1)
      assert.deepInclude((yield* automations.list(projectId))[0], { finished: true, nextAt: null })

      // Days on, nothing more of it; pausing it, or turning it on for a time gone, does nothing.
      clock.set('2026-10-28T09:00:00Z')
      yield* tick('Automations.clock')
      yield* automations.pause(automationId, actorId)
      assert.deepInclude(yield* Effect.flip(automations.turnOn(automationId, actorId)), { _tag: 'SchedulePassed' })
      assert.deepInclude(yield* automationRow(automationId), { state: 'finished' })
      assert.strictEqual((yield* occurrencesOf(automationId)).length, 1)
      // The person runs it again, and it stays finished.
      yield* automations.runNow(automationId, actorId)
      const again = yield* until(occurrencesOf(automationId), (rows) => rows[1]?.state === 'made')
      assert.strictEqual(again[1]?.cause, 'now')
      // A change that gives it no other time leaves it finished.
      yield* automations.change(automationId, { ...once, prompt: 'Write them again. [lead:finish] [lead:terse]' }, actorId)
      assert.deepInclude(yield* automationRow(automationId), { state: 'finished' })
      // Another time turns it on again, and it runs then.
      const later: AutomationDefinition = { ...once, schedule: { every: 'once', at: '2026-10-29T09:00' } }
      yield* automations.change(automationId, later, actorId)
      assert.deepInclude(yield* automationRow(automationId), { state: 'on' })
      assert.isUndefined((yield* automations.read(automationId)).finished)
      clock.set('2026-10-29T09:00:05Z')
      const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 3 && all[2]?.state === 'made')
      assert.deepInclude(rows[2], { cause: 'schedule', slot: '2026-10-29T09:00' })
      assert.deepInclude(yield* automationRow(automationId), { state: 'finished' })
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('run one set once on waking within twelve hours, or say it was missed; either way it is finished', () => {
    const clock = clockAt('2026-10-20T07:00:00Z')
    const once = (name: string, late: 'once' | 'skip' = 'once'): AutomationDefinition => ({
      ...NOTES,
      name,
      late,
      schedule: { every: 'once', at: '2026-10-20T09:00' },
    })
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const projectId = yield* opened
      const woke = yield* automations.make({ projectId, definition: once('Woke in time'), on: true, actorId })
      const skips = yield* automations.make({ projectId, definition: once('Skips it', 'skip'), on: true, actorId })
      // Asleep until 20:00 in London, eleven hours on.
      clock.set('2026-10-20T19:00:00Z')
      const [ran] = yield* until(occurrencesOf(woke), (rows) => rows[0]?.state === 'made')
      assert.deepInclude(ran, { slot: '2026-10-20T09:00' })
      const [missed] = yield* until(occurrencesOf(skips), (rows) => rows.length === 1)
      assert.deepInclude(missed, { state: 'missed', reason: 'Missed 9:00.' })
      assert.deepInclude(yield* automationRow(woke), { state: 'finished' })
      assert.deepInclude(yield* automationRow(skips), { state: 'finished' })
      // Closed past its window: missed.
      clock.set('2026-10-21T07:00:00Z')
      const lateOne = yield* automations.make({
        projectId,
        definition: { ...once('Too late'), schedule: { every: 'once', at: '2026-10-21T09:00' } },
        on: true,
        actorId,
      })
      clock.set('2026-10-21T20:30:00Z')
      const [past] = yield* until(occurrencesOf(lateOne), (rows) => rows.length === 1)
      assert.deepInclude(past, { state: 'missed', taskId: null })
      assert.deepInclude(yield* automationRow(lateOne), { state: 'finished' })
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('still run one set once whose time now reads as before it was turned on, as after the computer changed zones', () => {
    const clock = clockAt('2026-10-21T07:00:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const definition: AutomationDefinition = { ...NOTES, schedule: { every: 'once', at: '2026-10-21T09:00' } }
      const automationId = yield* automations.make({ projectId, definition, on: true, actorId })
      yield* sql`UPDATE automations SET since = '2026-10-21T08:30:00.000Z' WHERE id = ${automationId}`
      clock.set('2026-10-21T09:00:00Z')
      const [ran] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'made')
      assert.deepInclude(ran, { slot: '2026-10-21T09:00' })
      assert.deepInclude(yield* automationRow(automationId), { state: 'finished' })
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('don’t fire a one-time slot for a definition the person changed or removed while its run was being checked', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    const once = (at: string): AutomationDefinition => ({ ...NOTES, schedule: { every: 'once', at } })
    return Effect.gen(function* () {
      const automations = yield* Automations
      const limits = yield* Limits
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const rescheduled = yield* automations.make({ projectId, definition: once('2026-10-21T09:00'), on: true, actorId })
      // Between the clock reading its definition and recording its time, the checks of a run look at its agent: the person
      // acts then, once.
      const real = limits.standing
      let acts: Effect.Effect<unknown, unknown> | null = null
      limits.standing = ((input) => {
        const act = acts
        acts = null
        return Effect.flatMap(act ?? Effect.void, () => real(input))
      }) as typeof limits.standing
      acts = automations.change(rescheduled, once('2026-10-21T15:00'), actorId)
      clock.set('2026-10-21T08:00:05Z')
      yield* tick('Automations.clock')
      yield* tick('Automations.clock')
      assert.deepStrictEqual(yield* occurrencesOf(rescheduled), [])
      assert.deepInclude(yield* automationRow(rescheduled), { state: 'on' })
      // Its new time comes, and it runs then, once.
      clock.set('2026-10-21T14:00:05Z')
      const [ran] = yield* until(occurrencesOf(rescheduled), (rows) => rows[0]?.state === 'made')
      assert.deepInclude(ran, { slot: '2026-10-21T15:00' })
      assert.deepInclude(yield* automationRow(rescheduled), { state: 'finished' })

      // Removed in that moment, nothing of it starts.
      clock.set('2026-10-22T06:59:00Z')
      const removed = yield* automations.make({ projectId, definition: once('2026-10-22T09:00'), on: true, actorId })
      acts = automations.remove(removed, actorId)
      clock.set('2026-10-22T08:00:05Z')
      yield* tick('Automations.clock')
      yield* tick('Automations.clock')
      limits.standing = real
      assert.deepStrictEqual(yield* occurrencesOf(removed), [])
      assert.deepInclude(yield* automationRow(removed), { state: 'deleted' })
      const [tasks] = yield* sql<{ count: number }>`SELECT count(*) AS count FROM tasks`
      assert.strictEqual(tasks?.count, 1)
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('have their cards say finished by the time its occurrence is recorded, and after a stop in between', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const cards = Effect.map(
        sql<{ content: string }>`SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'automation' ORDER BY sequence`,
        (rows) => rows.map((row) => JSON.parse(row.content) as AutomationCard),
      )
      const definition: AutomationDefinition = { ...NOTES, schedule: { every: 'once', at: '2026-10-21T09:00' } }
      const automationId = yield* automations.propose({ projectId, threadId, definition, actorId })
      yield* automations.turnOn(automationId, actorId)
      assert.deepInclude((yield* cards)[0], { state: 'on' })
      clock.set('2026-10-21T08:00:05Z')
      yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'made')
      const [done] = yield* cards
      assert.deepInclude(done, { state: 'paused', finished: true, nextAt: null })

      // A stop after the occurrence was recorded, before the cards followed: the next look finds the card where it was.
      yield* sql`UPDATE automations SET state = 'on' WHERE id = ${automationId}`
      yield* sql`UPDATE thread_items SET content = json_remove(json_set(content, '$.state', 'on', '$.nextAt', '2026-10-21T08:00:00.000Z'), '$.finished')
        WHERE thread_id = ${threadId} AND kind = 'automation'`
      assert.deepInclude((yield* cards)[0], { state: 'on' })
      assert.isUndefined((yield* cards)[0]?.finished)
      clock.set('2026-10-21T08:05:00Z')
      yield* until(cards, (all) => all[0]?.finished === true)
      assert.deepInclude(yield* automationRow(automationId), { state: 'finished' })
      assert.strictEqual((yield* occurrencesOf(automationId)).length, 1)
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('are finished by a skipped time too, saying why', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const projectId = yield* opened
      const definition: AutomationDefinition = { ...NOTES, schedule: { every: 'once', at: '2026-10-21T09:00' } }
      const automationId = yield* automations.make({ projectId, definition, on: true, actorId })
      yield* automations.setAllPaused(true)
      clock.set('2026-10-21T08:00:05Z')
      const [skipped] = yield* until(occurrencesOf(automationId), (rows) => rows.length === 1)
      assert.deepInclude(skipped, { state: 'skipped', reason: 'Every automation was paused.' })
      assert.deepInclude(yield* automationRow(automationId), { state: 'finished' })
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('can’t be set to run once in the past: made, proposed, changed, turned on or undone to it', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    const once = (at: string): AutomationDefinition => ({ ...NOTES, schedule: { every: 'once', at } })
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const cards = Effect.map(
        sql<{ id: string; content: string }>`
          SELECT id, content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'automation' ORDER BY sequence`,
        (rows) => rows.map((row) => ({ id: row.id, ...(JSON.parse(row.content) as AutomationCard) })),
      )
      const refused = <A>(effect: Effect.Effect<A, unknown>) =>
        Effect.map(Effect.flip(effect), (error) => assert.deepInclude(error, { _tag: 'SchedulePassed' }))
      // 11:00 in London: 10:00 today has passed.
      yield* refused(automations.make({ projectId, definition: once('2026-10-21T10:00'), actorId }))
      yield* refused(automations.make({ projectId, definition: once('2026-10-21T10:00'), on: true, actorId }))
      yield* refused(automations.propose({ projectId, threadId, definition: once('2026-10-21T11:00'), actorId }))
      const automationId = yield* automations.propose({ projectId, threadId, definition: once('2026-10-21T12:00'), actorId })
      assert.strictEqual((yield* cards)[0]?.nextAt, '2026-10-21T11:00:00.000Z')
      yield* refused(automations.change(automationId, once('2026-10-20T12:00'), actorId))
      yield* refused(automations.changeFor({ automationId, threadId, definition: once('2026-10-20T12:00'), actorId }))
      // Its time passes before the person turns it on: it says no next time, and can't be turned on, or asked to resume.
      clock.set('2026-10-21T12:00:00Z')
      assert.isNull((yield* automations.read(automationId)).nextAt)
      yield* refused(automations.turnOn(automationId, actorId))
      yield* refused(automations.ask({ automationId, threadId, what: 'resume' }))
      // Its other words can still change, and given a time to come it turns on.
      yield* automations.change(automationId, { ...once('2026-10-21T12:00'), name: 'Notes' }, actorId)
      yield* automations.change(automationId, once('2026-10-22T09:00'), actorId)
      yield* automations.turnOn(automationId, actorId)
      assert.deepInclude(yield* automationRow(automationId), { state: 'on' })

      // The coordinator moves it, and the person undoes that once the old time has gone: it isn't turned back on for then.
      yield* automations.changeFor({ automationId, threadId, definition: once('2026-10-23T09:00'), actorId })
      const moved = (yield* cards).at(-1)?.id ?? ''
      clock.set('2026-10-22T12:00:00Z')
      yield* refused(automations.undo(moved, actorId))
      assert.deepInclude(yield* automationRow(automationId), { state: 'proposed' })
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('keep a finished one finished through the coordinator’s changes, and turn it on again only with the person', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    const once: AutomationDefinition = { ...NOTES, schedule: { every: 'once', at: '2026-10-21T09:00' } }
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const cards = Effect.map(
        sql<{ id: string; content: string }>`
          SELECT id, content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'automation' ORDER BY sequence`,
        (rows) => rows.map((row) => ({ id: row.id, ...(JSON.parse(row.content) as AutomationCard) })),
      )
      const automationId = yield* automations.propose({ projectId, threadId, definition: once, actorId })
      yield* automations.turnOn(automationId, actorId)
      clock.set('2026-10-21T08:00:05Z')
      yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'made')
      assert.deepInclude((yield* cards)[0], { state: 'paused', finished: true, nextAt: null })

      // New words, the same time: it stays finished, and its card says so.
      assert.deepStrictEqual(
        yield* automations.changeFor({ automationId, threadId, definition: { ...once, prompt: 'Write more.' }, actorId }),
        { again: false, finished: true },
      )
      assert.deepInclude((yield* cards).at(-1), { state: 'paused', finished: true })
      // Another time: it waits for the person to turn it on.
      const friday: AutomationDefinition = { ...once, schedule: { every: 'once', at: '2026-10-23T09:00' } }
      assert.deepStrictEqual(yield* automations.changeFor({ automationId, threadId, definition: friday, actorId }), { again: true })
      assert.deepInclude(yield* automationRow(automationId), { state: 'proposed' })
      // Undone, it is finished again, with the time that has passed.
      yield* automations.undo((yield* cards).at(-1)?.id ?? '', actorId)
      const back = yield* automations.read(automationId)
      assert.deepInclude(back, { state: 'paused', finished: true })
      assert.deepInclude(back.definition, { schedule: once.schedule })
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('count no slot from before they were turned on, and run none while they are off', () => {
    const clock = clockAt('2026-10-21T08:30:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* opened
      const on = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
      const proposed = yield* automations.make({ projectId, definition: NOTES, actorId: instance.personId })
      yield* Effect.sleep('400 millis')
      // Wednesday's 9:00 came before it was turned on at 9:30.
      assert.deepStrictEqual(yield* occurrencesOf(on), [])
      clock.set('2026-10-22T08:00:05Z')
      yield* until(occurrencesOf(on), (rows) => rows.length === 1)
      yield* Effect.sleep('300 millis')
      assert.deepStrictEqual(yield* occurrencesOf(proposed), [])
      // Not on yet, it says when it would first run.
      assert.strictEqual((yield* automations.read(proposed)).nextAt, '2026-10-23T08:00:00.000Z')
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('skip a slot while their last run still goes, or while every automation is paused; Run now still runs, once at a time', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    // A lead that never reports: its run goes on.
    const going: AutomationDefinition = { ...NOTES, prompt: 'Write release notes.' }
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: going, on: true, actorId: instance.personId })
      clock.set('2026-10-21T08:00:05Z')
      yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'running')
      // Thursday's comes while Wednesday's still goes.
      clock.set('2026-10-22T08:00:05Z')
      const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2)
      assert.deepInclude(rows[1], { slot: '2026-10-22T09:00', state: 'skipped', reason: 'Its last run was still going.' })
      // Run now says so, rather than skipping.
      const refused = yield* Effect.flip(automations.runNow(automationId, instance.personId))
      assert.instanceOf(refused, AutomationRefused)
      assert.strictEqual((refused as AutomationRefused).message, 'Its last run was still going.')

      // Done with it, and every automation paused: Friday's is skipped, saying so; Run now runs it.
      yield* sql`UPDATE automation_occurrences SET state = 'failed', ended_at = ${new Date(clock.now()).toISOString()}, reason = 'Stopped.' WHERE automation_id = ${automationId} AND state = 'running'`
      yield* automations.setAllPaused(true)
      assert.isTrue(yield* automations.allPaused)
      assert.isNull((yield* automations.read(automationId)).nextAt)
      clock.set('2026-10-23T08:00:05Z')
      const paused = yield* until(occurrencesOf(automationId), (all) => all.length === 3)
      assert.deepInclude(paused[2], { state: 'skipped', reason: 'Every automation was paused.' })
      yield* automations.runNow(automationId, instance.personId)
      const now = yield* until(occurrencesOf(automationId), (all) => all.length === 4)
      assert.strictEqual(now[3]?.cause, 'now')
      assert.match(now[3]?.slot ?? '', /^now:occ_/)
      yield* automations.setAllPaused(false)
      assert.isFalse(yield* automations.allPaused)
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('pause themselves after three failures in a row, saying why, and run again once turned back on', () => {
    const clock = clockAt('2026-10-19T08:00:05Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      // Its tasks can't be made.
      yield* sql.unsafe(
        "CREATE TRIGGER no_notes BEFORE INSERT ON tasks WHEN NEW.title LIKE 'Release notes%' BEGIN SELECT RAISE(ABORT, 'No notes'); END",
      )
      const automationId = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
      yield* sql`UPDATE automations SET since = '2026-10-19T07:00:00.000Z' WHERE id = ${automationId}`
      for (const [day, count] of [
        ['2026-10-19', 1],
        ['2026-10-20', 2],
        ['2026-10-21', 3],
      ] as const) {
        clock.set(`${day}T08:00:05Z`)
        yield* until(occurrencesOf(automationId), (rows) => rows.length === count && rows.every((row) => row.state === 'failed'))
      }
      const row = yield* until(
        Effect.map(automationRow(automationId), (one) => (one === undefined ? [] : [one])),
        (rows) => rows[0]?.state === 'paused',
      )
      assert.deepInclude(row[0], {
        pausedBy: 'itself',
        pauseReason: 'Its last 3 runs failed. The last: Althar couldn’t start its task.',
      })
      const view = yield* automations.read(automationId)
      assert.strictEqual(view.pausedBy, 'itself')
      assert.isNull(view.nextAt)
      // Paused, Thursday's doesn't come; turned on again, Friday's does.
      clock.set('2026-10-22T08:00:05Z')
      yield* Effect.sleep('300 millis')
      assert.strictEqual((yield* occurrencesOf(automationId)).length, 3)
      yield* sql.unsafe('DROP TRIGGER no_notes')
      yield* automations.turnOn(automationId, instance.personId)
      assert.deepInclude(yield* automationRow(automationId), { state: 'on', pausedBy: null, pauseReason: null })
      clock.set('2026-10-23T08:00:05Z')
      yield* until(occurrencesOf(automationId), (rows) => rows.length === 4 && rows[3]?.state === 'made')
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('are proposed by the coordinator to run once, on a date and a time still to come', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const queries = yield* Queries
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const coordinator: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      const propose = (when: object, name = 'Check the errors') =>
        callTool(coordinator, 'propose_automation', {
          name,
          prompt: 'Check. [lead:finish] [lead:terse]',
          when,
          lead: { agent: 'codex' },
          ends_in: 'nothing',
        })

      assert.match(
        yield* propose({ once_on: '2026-10-22', at: '9:00' }),
        /^Proposed the automation “Check the errors”, once, on Thursday 22 October at 9:00\./,
      )
      const [card] = (yield* queries.coordinator(projectId)).items.flatMap((item): ReadonlyArray<HeardAutomationCard> =>
        item.kind === 'automation' ? [item.content] : [],
      )
      assert.deepStrictEqual(card?.definition.schedule, { every: 'once', at: '2026-10-22T09:00' })
      assert.strictEqual(card?.nextAt, '2026-10-22T08:00:00.000Z')

      // Gone by, a day there isn't, or said two ways at once.
      assert.match(yield* propose({ once_on: '2026-10-21', at: '09:00' }, 'Past'), /That time has passed/)
      assert.match(yield* propose({ once_on: '2026-02-29', at: '09:00' }, 'Bad'), /Say when as days and a time/)
      assert.match(yield* propose({ once_on: '2026-10-22', at: '09:00', days: ['monday'] }, 'Bad'), /Say when as/)
      assert.match(yield* propose({ once_on: '2026-10-22', every_hour_at: 5 }, 'Bad'), /Say when as/)
      assert.match(yield* propose({ once_on: '2026-10-22' }, 'Bad'), /Say when as/)
      assert.match(yield* propose({ once_on: '2026-10-22', at: '25:00' }, 'Bad'), /Say when as/)
      assert.match(yield* propose({ once_on: '2026-10-22', at: '9:7' }, 'Bad'), /Say when as/)

      const automationId = card?.automationId ?? ''
      assert.match(
        yield* callTool(coordinator, 'change_automation', { automation: automationId, when: { once_on: '2026-10-20', at: '09:00' } }),
        /That time has passed/,
      )
      // Its time gone by while the person didn't turn it on: nothing asks them to resume it.
      clock.set('2026-10-23T10:00:00Z')
      assert.match(yield* callTool(coordinator, 'resume_automation', { automation: automationId }), /That time has passed/)

      // Run and done, it says so, and isn't resumed.
      yield* automations.change(
        automationId,
        { ...(yield* automations.read(automationId)).definition, schedule: { every: 'once', at: '2026-10-23T12:00' } },
        instance.personId,
      )
      yield* automations.turnOn(automationId, instance.personId)
      clock.set('2026-10-23T11:00:05Z')
      yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'made')
      assert.match(
        yield* callTool(coordinator, 'list_automations'),
        /once, on Friday 23 October at 12:00, a task from its prompt; finished: its one time has come; last run made/,
      )
      assert.match(yield* callTool(coordinator, 'resume_automation', { automation: automationId }), /is finished: it runs once/)
      assert.match(
        yield* callTool(coordinator, 'change_automation', { automation: automationId, prompt: 'Check again.' }),
        /It is finished, so nothing of it starts unless the person runs it again/,
      )
    }).pipe(Effect.provide(clock.on(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { automations: clock.options }))))))
  })

  it.live(
    'are proposed by the coordinator on a card the person turns on; a change that reaches further waits for them, and Undo puts it back',
    () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      return Effect.gen(function* () {
        const automations = yield* Automations
        const instance = yield* Instance
        const queries = yield* Queries
        const projectId = yield* opened
        const threadId = yield* (yield* Coordinator).thread(projectId)
        const coordinator: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
        const cards = Effect.map(queries.coordinator(projectId), (snapshot) =>
          snapshot.items.flatMap((item): ReadonlyArray<HeardAutomationCard & { readonly itemId: string }> =>
            item.kind === 'automation' ? [{ ...item.content, itemId: item.id }] : [],
          ),
        )

        const proposed = yield* callTool(coordinator, 'propose_automation', {
          name: 'Release notes',
          prompt: 'Write release notes from what merged this week.',
          when: { days: ['friday'], at: '16:00' },
          lead: { agent: 'codex' },
          ends_in: 'nothing',
        })
        assert.match(
          proposed,
          /^Proposed the automation “Release notes”, every Friday at 16:00\. Nothing runs until the person turns it on/,
        )
        const [card] = yield* cards
        assert.deepInclude(card, { state: 'proposed', was: null, ask: null, nextAt: '2026-10-23T15:00:00.000Z' })
        assert.deepInclude(card?.definition, {
          name: 'Release notes',
          schedule: { every: 'week', days: [5], at: '16:00' },
          allowEverything: true,
          minutes: 45,
        })
        const automationId = card?.automationId ?? ''
        assert.match(
          yield* callTool(coordinator, 'list_automations'),
          /“Release notes” \(auto_[0-9a-f]+\): every Friday at 16:00, a task from its prompt; waiting for the person to turn it on/,
        )

        // Changed by the person on its card before it is on, the card shows it as changed.
        yield* automations.change(automationId, { ...(yield* automations.read(automationId)).definition, minutes: 30 }, instance.personId)
        assert.strictEqual((yield* cards)[0]?.definition.minutes, 30)
        yield* automations.turnOn(automationId, instance.personId)
        assert.deepInclude((yield* cards)[0], { state: 'on', nextAt: '2026-10-23T15:00:00.000Z' })

        // A shorter time holds as it is; another day reaches further, so it waits for the person, its card saying what it was.
        assert.match(
          yield* callTool(coordinator, 'change_automation', { automation: 'release notes', minutes: 20 }),
          /holds from its next run/,
        )
        assert.strictEqual((yield* automationRow(automationId))?.state, 'on')
        assert.match(
          yield* callTool(coordinator, 'change_automation', { automation: automationId, when: { days: ['monday'], at: '09:00' } }),
          /waits for the person to turn it on again/,
        )
        assert.strictEqual((yield* automationRow(automationId))?.state, 'proposed')
        const changed = (yield* cards).at(-1)
        assert.deepStrictEqual(changed?.was?.schedule, { every: 'week', days: [5], at: '16:00' })
        assert.deepStrictEqual(changed?.definition.schedule, { every: 'week', days: [1], at: '09:00' })
        yield* automations.undo(changed?.itemId ?? '', instance.personId)
        const back = yield* automations.read(automationId)
        assert.deepStrictEqual(back.definition.schedule, { every: 'week', days: [5], at: '16:00' })
        assert.strictEqual(back.state, 'on')

        // Paused in words; resumed and run now only on a card the person presses.
        assert.match(yield* callTool(coordinator, 'pause_automation', { automation: 'Release notes' }), /^Paused “Release notes”/)
        assert.match(yield* callTool(coordinator, 'resume_automation', { automation: 'Release notes' }), /on a card/)
        const asked = (yield* cards).at(-1)
        assert.deepStrictEqual(asked?.ask, { what: 'resume', done: false })
        assert.strictEqual((yield* automationRow(automationId))?.state, 'paused')
        yield* automations.turnOn(automationId, instance.personId, asked?.itemId)
        assert.deepStrictEqual((yield* cards).at(-1)?.ask, { what: 'resume', done: true })
        assert.strictEqual((yield* automationRow(automationId))?.state, 'on')
        assert.match(yield* callTool(coordinator, 'run_automation_now', { automation: 'Release notes' }), /on a card/)
        assert.deepStrictEqual((yield* cards).at(-1)?.ask, { what: 'run', done: false })

        // What it can't read is said to it.
        assert.match(yield* callTool(coordinator, 'pause_automation', { automation: 'Nothing' }), /no automation called Nothing/)
        assert.match(
          yield* callTool(coordinator, 'propose_automation', {
            name: 'Bad',
            prompt: 'x',
            when: { at: '9am' },
            lead: { agent: 'codex' },
            ends_in: 'nothing',
          }),
          /Say when as days and a time/,
        )
        // Any agent leads a review, Codex included.
        assert.notMatch(
          yield* callTool(coordinator, 'propose_automation', {
            name: 'Morning review on Codex',
            prompt: 'Review the new pull requests.',
            when: { at: '09:00' },
            lead: { agent: 'codex' },
            ends_in: 'reviews',
            review_requested: true,
          }),
          /can't be held to reading only|can't lead a review/,
        )
        const requested = yield* automations.find(projectId, 'Morning review on Codex')
        assert.deepStrictEqual(requested.definition.work, { kind: 'review', reviewRequested: true })
        assert.include(yield* callTool(coordinator, 'list_automations'), 'reviews only pull requests asking for your review')
        yield* callTool(coordinator, 'change_automation', { automation: requested.id, prompt: 'Review requests for me.' })
        assert.deepStrictEqual((yield* automations.read(requested.id)).definition.work, { kind: 'review', reviewRequested: true })
        yield* callTool(coordinator, 'change_automation', { automation: requested.id, new_pushes: true })
        assert.deepStrictEqual((yield* automations.read(requested.id)).definition.work, {
          kind: 'review',
          reviewRequested: true,
          newPushes: true,
        })
        assert.include(yield* callTool(coordinator, 'list_automations'), 'for your review, again once new commits are pushed')
        yield* callTool(coordinator, 'change_automation', { automation: requested.id, review_requested: false, new_pushes: false })
        assert.deepStrictEqual((yield* automations.read(requested.id)).definition.work, { kind: 'review' })
        assert.match(
          yield* callTool(coordinator, 'change_automation', { automation: automationId, new_pushes: true }),
          /Only an automation that reviews pull requests can filter by requested reviewer or review new pushes/,
        )
        for (const one of yield* automations.list(projectId))
          if (one.id !== automationId) yield* automations.remove(one.id, instance.personId)
        yield* automations.remove(automationId, instance.personId)
        assert.strictEqual((yield* automations.list(projectId)).length, 0)
        assert.deepInclude((yield* cards)[0], { state: 'deleted' })
      }).pipe(Effect.provide(clock.on(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { automations: clock.options }))))))
    },
  )

  it.live('restores paused and unchanged definitions on Undo and leaves a proposal’s first card alone', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const cards = sql<{ id: string; content: string }>`
        SELECT id, content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'automation' ORDER BY sequence`
      const automationId = yield* automations.propose({ projectId, threadId, actorId, definition: NOTES })
      const original = (yield* cards)[0]?.id ?? ''
      assert.deepInclude(yield* Effect.flip(automations.undo('missing', actorId)), { _tag: 'NotFound', kind: 'thread item' })
      assert.deepInclude(yield* Effect.flip(automations.read('missing')), { _tag: 'NotFound', kind: 'automation' })
      assert.deepInclude(yield* Effect.flip(automations.make({ projectId: 'missing', actorId, definition: NOTES })), {
        _tag: 'NotFound',
        kind: 'project',
      })
      yield* automations.pause(automationId, actorId)
      yield* automations.undo(original, actorId)
      assert.deepInclude(yield* automationRow(automationId), { definition: 1, state: 'proposed' })

      // Answering an old card keeps the original start time and doesn't attach an answer to an ordinary proposal.
      yield* automations.turnOn(automationId, actorId, original)
      const started = sql<{ since: string; revision: number }>`SELECT since, revision FROM automations WHERE id = ${automationId}`
      const before = yield* started
      clock.set('2026-10-21T11:00:00Z')
      yield* automations.turnOn(automationId, actorId, 'missing')
      assert.deepStrictEqual(yield* started, before)
      assert.isNull((JSON.parse((yield* cards)[0]?.content ?? '{}') as AutomationCard).ask)

      yield* automations.pause(automationId, actorId)
      yield* automations.pause(automationId, actorId)
      const change = (definition: AutomationDefinition) => automations.changeFor({ automationId, threadId, actorId, definition })
      assert.deepStrictEqual(yield* change({ ...NOTES, prompt: 'Write more.' }), { again: true })
      assert.strictEqual((yield* automations.read(automationId)).state, 'proposed')
      yield* automations.undo((yield* cards).at(-1)?.id ?? '', actorId)
      assert.deepInclude(yield* automations.read(automationId), { definition: NOTES, state: 'paused', pausedBy: 'person', nextAt: null })
      assert.deepStrictEqual(yield* change({ ...NOTES, minutes: 30 }), { again: false })
      yield* automations.undo((yield* cards).at(-1)?.id ?? '', actorId)
      assert.deepInclude(yield* automations.read(automationId), { definition: NOTES, state: 'paused' })
      yield* automations.setPostsReviews(automationId, true, actorId)
      assert.isTrue((yield* automations.read(automationId)).postsReviews)
      yield* automations.setPostsReviews(automationId, false, actorId)
      assert.isFalse((yield* automations.read(automationId)).postsReviews)
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('turns on and runs only as the person saw it: one the coordinator changed since goes nothing until they press again', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const cards = Effect.map(
        sql<{ content: string }>`SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'automation' ORDER BY sequence`,
        (rows) => rows.map((row) => JSON.parse(row.content) as AutomationCard),
      )
      const automationId = yield* automations.propose({ projectId, threadId, actorId, definition: NOTES })
      const [seen] = yield* cards
      assert.strictEqual(seen?.revision, 1)
      // The coordinator changes it after the person's window showed it, as a socket's message may ask: their presses of what
      // they saw change nothing.
      yield* automations.changeFor({ automationId, threadId, actorId, definition: { ...NOTES, prompt: 'Write it all again.' } })
      assert.deepInclude(yield* Effect.flip(automations.turnOn(automationId, actorId, undefined, 1)), {
        _tag: 'DraftChanged',
        what: 'automation',
      })
      assert.deepInclude(yield* Effect.flip(automations.runNow(automationId, actorId, undefined, 1)), {
        _tag: 'DraftChanged',
        what: 'automation',
      })
      assert.deepInclude(yield* automationRow(automationId), { definition: 2, state: 'proposed' })
      // Its cards show it as it is now, and pressed again from them, it turns on.
      assert.deepStrictEqual(
        (yield* cards).map((card) => card.revision),
        [2, 2],
      )
      assert.strictEqual((yield* automations.read(automationId)).revision, 2)
      yield* automations.turnOn(automationId, actorId, undefined, 2)
      assert.strictEqual((yield* automationRow(automationId))?.state, 'on')
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('leaves an unreadable saved definition out of the list and clears its scheduled time on the card', () =>
    Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const automationId = yield* automations.propose({ projectId, threadId, actorId, definition: NOTES })
      yield* sql`UPDATE automation_definitions SET parts = '{}' WHERE automation_id = ${automationId}`
      yield* automations.turnOn(automationId, actorId)
      const [card] = yield* sql<{ content: string }>`SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'automation'`
      assert.deepInclude(JSON.parse(card?.content ?? '{}'), { state: 'on', nextAt: null, definition: NOTES })
      assert.deepStrictEqual(yield* automations.list(projectId), [])
      assert.deepInclude(yield* Effect.flip(automations.read(automationId)), { message: "“Release notes” can't be read; make it again." })
      assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps a card that doesn’t read whole where its automation stands, and what it kept as it kept it', () =>
    Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const automationId = yield* automations.propose({ projectId, threadId, actorId, definition: NOTES })
      yield* sql`UPDATE thread_items SET content = json_set(content, '$.ask', 'odd') WHERE thread_id = ${threadId} AND kind = 'automation'`
      yield* automations.turnOn(automationId, actorId)
      const [card] = yield* sql<{ content: string }>`SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'automation'`
      assert.deepInclude(JSON.parse(card?.content ?? '{}'), { state: 'on', ask: 'odd' })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses a run at the open pull request limit and the day’s run limit', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const automationId = yield* automations.make({
        projectId,
        actorId,
        definition: { ...NOTES, work: { kind: 'task', review: null, end: 'draft' } },
      })
      const task = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Open changes',
      })
      const at = yield* timestamp
      for (let index = 1; index <= OPEN_AT_ONCE; index++) {
        yield* sql`INSERT INTO external_links ${sql.insert({
          id: yield* newId(Ids.externalLink),
          projectId,
          taskId: task.taskId,
          product: 'github',
          kind: 'change',
          externalId: String(index),
          ref: `#${index}`,
          key: `meridian/api#${index}`,
          url: `${HOST}/meridian/api/pull/${index}`,
          ...snapshotColumns({ state: 'open' }),
          createdAt: at,
          updatedAt: at,
        })}`
      }
      const history = yield* Effect.forEach(
        Arr.makeBy(RUNS_A_DAY, (index) => index),
        (index) =>
          Effect.map(newId(Ids.automationOccurrence), (id) => ({
            id,
            projectId,
            automationId,
            definition: 1,
            cause: 'now',
            slot: `now:${id}`,
            state: 'made',
            taskId: index === 0 ? task.taskId : null,
            dueAt: at,
            firedAt: at,
            endedAt: at,
          })),
      )
      yield* sql`INSERT INTO automation_occurrences ${sql.insert(history)}`
      const run = automations.runNow(automationId, actorId)
      assert.deepInclude(yield* Effect.flip(run), { message: `${OPEN_AT_ONCE} of its pull requests were open.` })
      yield* sql`UPDATE external_links SET snapshot = '{"state":"merged"}', state = 'merged' WHERE task_id = ${task.taskId}`
      assert.deepInclude(yield* Effect.flip(run), { message: `Automations had run ${RUNS_A_DAY} times today.` })
      assert.lengthOf(yield* occurrencesOf(automationId), RUNS_A_DAY)
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('distinguishes a review listing the host refused from a project with no connected review host', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    const { at, github } = withOneToReview()
    const connectors = fakeConnectors({
      github: {
        ...github,
        listChanges: () => Effect.fail(new ConnectorFailed({ product: 'github', reason: 'forbidden', message: 'Listing denied.' })),
      },
    })
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const disconnected = yield* opened
      const connected = yield* openedOn(at.working)
      for (const [projectId, reason] of [
        [disconnected, 'None of the project’s repositories is on a host connected for pull request reviews.'],
        [connected, 'Listing denied.'],
      ] as const) {
        const automationId = yield* automations.make({ projectId, actorId, definition: REVIEW })
        yield* automations.runNow(automationId, actorId)
        const [run] = yield* occurrencesOf(automationId)
        assert.deepInclude(run, { state: 'failed', taskId: null })
        assert.include(run?.reason ?? '', reason)
      }
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, connectors }))))
  })

  it.live('reports reviews left for another run and records which listed pull requests closed before review', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    const at = hosted()
    const github = makeFakeService({ pushUrl: () => at.bare })
    const path = ['meridian', 'api']
    github.addRepository(path)
    for (let index = 1; index <= REVIEWS_A_RUN + 1; index++)
      github.addPullRequest({ path, title: `Fix ${index}`, author: 'teammate', body: '' })
    const connectors = fakeConnectors({
      github: {
        ...github,
        listChanges: (...args) =>
          Effect.tap(github.listChanges(...args), ({ changes }) =>
            Effect.sync(() => {
              // The teammates close their pull requests after the listing, before the automation reads each.
              for (const change of changes) github.close(change.number)
            }),
          ),
      },
    })
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const projectId = yield* openedOn(at.working)
      const automationId = yield* automations.make({ projectId, actorId, definition: REVIEW })
      yield* automations.runNow(automationId, actorId)
      const [listing, ...reviews] = yield* occurrencesOf(automationId)
      assert.deepInclude(listing, { state: 'made', reason: `Found ${REVIEWS_A_RUN} new pull requests; 1 more wait for its next run.` })
      assert.lengthOf(reviews, REVIEWS_A_RUN)
      for (const [index, review] of reviews.entries()) {
        assert.deepInclude(review, { state: 'failed', taskId: null, subjectTitle: `#${index + 1} Fix ${index + 1}` })
        assert.include(review.reason, 'is closed, so there’s nothing to review.')
      }
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, connectors }))))
  })

  it.live('waits for the computer to settle before taking a late slot', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, actorId, definition: NOTES, on: true })
      clock.set('2026-10-21T08:08:00Z')
      yield* automations.setAllPaused(false)
      yield* Effect.sleep('300 millis')
      assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
      clock.set('2026-10-21T08:11:00Z')
      yield* automations.setAllPaused(false)
      const [run] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.taskId != null)
      assert.deepInclude(run, { cause: 'schedule', slot: '2026-10-21T09:00' })
      assert.lengthOf(yield* occurrencesOf(automationId), 1)
    }).pipe(
      Effect.provide(
        clock.on(runtime(':memory:', {}, { automations: { ...clock.options, tick: Duration.minutes(1), settle: Duration.minutes(2) } })),
      ),
    )
  })

  it.live('keeps failure streaks by slot even when one of the slot’s reviews is unfinished or made something', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const { personId: actorId } = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, actorId, definition: REVIEW, on: true })
      const at = yield* timestamp
      const previous = [
        ['monday', '', 'failed'],
        ['tuesday', 'first', 'failed'],
        ['tuesday', 'second', 'made'],
        ['wednesday', 'first', 'failed'],
        ['wednesday', 'second', 'skipped'],
        ['thursday', 'first', 'failed'],
        ['thursday', 'second', 'nothing'],
      ] as const
      const rows = yield* Effect.forEach(previous, ([slot, subject, state], index) =>
        Effect.map(newId(Ids.automationOccurrence), (id) => ({
          id,
          projectId,
          automationId,
          definition: 1,
          cause: 'now',
          slot,
          subject,
          state,
          dueAt: at,
          firedAt: new Date(Date.parse(at) - (previous.length - index) * 1000).toISOString(),
          endedAt: at,
        })),
      )
      yield* sql`INSERT INTO automation_occurrences ${sql.insert(rows)}`
      // With the newest slot mixed, two failed slots can be ignored by the older made slot.
      yield* automations.runNow(automationId, actorId)
      assert.strictEqual((yield* automations.read(automationId)).state, 'on')

      // A sibling still starting leaves the slot without an outcome, even with a failed sibling.
      const orphan = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Review stopped before starting',
      })
      yield* (yield* Tasks).abandon({ envelope: yield* Runtime.envelope('task.abandon', {}), taskId: orphan.taskId })
      yield* sql`UPDATE automation_occurrences SET state = 'starting', ended_at = NULL
        WHERE automation_id = ${automationId} AND slot = 'thursday' AND subject = 'second'`
      const failed = yield* newId(Ids.automationOccurrence)
      yield* sql`INSERT INTO automation_occurrences ${sql.insert({
        id: failed,
        projectId,
        automationId,
        definition: 1,
        cause: 'now',
        slot: 'friday',
        subject: 'first',
        state: 'running',
        taskId: orphan.taskId,
        dueAt: at,
        firedAt: yield* timestamp,
      })}`
      const [run] = yield* until(
        sql<{ state: string; reason: string }>`SELECT state, reason FROM automation_occurrences WHERE id = ${failed}`,
        (runs) => runs[0]?.state === 'failed',
      )
      assert.deepStrictEqual(run, { state: 'failed', reason: 'Its task was abandoned.' })
      assert.deepInclude(yield* automations.read(automationId), { state: 'paused', pausedBy: 'itself' })
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('run on an agent that pays per use, as on any other', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
      yield* automations.runNow(automationId, instance.personId)
      const [ran] = yield* until(occurrencesOf(automationId), (all) => all[0]?.state === 'made')
      assert.isNull(ran?.reason)
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, perUse: ['codex'] }))))
  })

  it.live(
    'a run whose lead finished, and only its review has worked past its minutes, goes on without the review and succeeds, not stopped',
    () => {
      const clock = clockAt('2026-10-21T07:59:00Z')
      // A lead that finishes at once, and a reviewer that never does, kept to five minutes.
      const reviewed: AutomationDefinition = {
        ...NOTES,
        prompt: 'Check the dependencies. [lead:finish] [lead:edit] [review:wait]',
        work: { kind: 'task', review: { agentId: 'codex', model: null }, end: 'ready' },
        minutes: 5,
      }
      const { at, github } = withOneToReview()
      return Effect.gen(function* () {
        const automations = yield* Automations
        const instance = yield* Instance
        const sql = yield* SqlClient.SqlClient
        const projectId = yield* openedOn(at.working)
        const automationId = yield* automations.make({ projectId, definition: reviewed, on: true, actorId: instance.personId })
        clock.set('2026-10-21T08:00:05Z')
        const [running] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'running')
        const taskId = running?.taskId ?? ''
        // Its review is what works on: its lead's step is done.
        yield* until(
          sql<{ n: number }>`
          SELECT count(*) AS n FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
          JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${taskId} AND n.node_key = 'review' AND a.state = 'running'`,
          (rows) => (rows[0]?.n ?? 0) > 0,
        )
        // Its turns, as if the review had gone on for ten minutes.
        yield* sql`
        UPDATE turn_deliveries SET delivered_at = ${new Date(clock.now() - 10 * 60_000).toISOString()}
        WHERE thread_id IN (SELECT id FROM threads WHERE task_id = ${taskId})`
        const [made] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state !== 'running')
        assert.deepInclude(made, { state: 'made', reason: null })
        const [run] = yield* until(
          sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${taskId}`,
          (rows) => rows[0]?.state === 'succeeded',
        )
        assert.strictEqual(run?.state, 'succeeded')
        const [review] = yield* sql<{ state: string }>`
        SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id WHERE n.node_key = 'review' AND n.execution_id IN
          (SELECT e.id FROM workflow_executions e JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${taskId})`
        assert.strictEqual(review?.state, 'cancelled')
        // Its card is the person's to settle, not stopped.
        const cards = yield* Effect.map(Effect.orDie((yield* Queries).coordinator(projectId)), (snapshot) =>
          snapshot.items.flatMap((item) => (item.kind === 'task' && item.content.taskId === taskId ? [item.content] : [])),
        )
        assert.strictEqual(cards[0]?.phase, 'ready')
      }).pipe(
        Effect.provide(
          clock.on(
            Queries.layer.pipe(
              Layer.provideMerge(runtime(':memory:', {}, { automations: clock.options, connectors: fakeConnectors({ github }) })),
            ),
          ),
        ),
      )
    },
  )

  it.live('stop a run that has worked its minutes, which failed saying so', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    // A lead that never reports, kept to five minutes.
    const going: AutomationDefinition = { ...NOTES, prompt: 'Write release notes.', minutes: 5 }
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: going, on: true, actorId: instance.personId })
      clock.set('2026-10-21T08:00:05Z')
      const [running] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'running')
      yield* until(
        sql<{ n: number }>`
          SELECT count(*) AS n FROM turn_deliveries t JOIN threads h ON h.id = t.thread_id
          WHERE h.task_id = ${running?.taskId ?? ''} AND t.delivered_at IS NOT NULL`,
        (rows) => (rows[0]?.n ?? 0) > 0,
      )
      // Its turns, as if they had gone on for ten minutes.
      yield* sql`
        UPDATE turn_deliveries SET delivered_at = ${new Date(clock.now() - 10 * 60_000).toISOString()}
        WHERE thread_id IN (SELECT id FROM threads WHERE task_id = ${running?.taskId ?? ''})`
      const [stopped] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'failed')
      assert.strictEqual(stopped?.reason, 'Stopped after 5 minutes of work.')
      yield* until(
        sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${running?.taskId ?? ''}`,
        (rows) => rows[0]?.state === 'suspended',
      )
      // Its card says Althar stopped it, and when: as the run stopped, not as a turn its lead was sent after without the run
      // carried on (as the board's Carry on once did) ended.
      const cardOf = Effect.map(Effect.orDie((yield* Queries).coordinator(projectId)), (snapshot) =>
        snapshot.items.flatMap((item) => (item.kind === 'task' && item.content.taskId === running?.taskId ? [item.content] : [])),
      )
      const [attempt] = yield* sql<{ endedAt: string }>`
        SELECT a.ended_at AS ended_at FROM run_attempts a JOIN runs r ON r.id = a.run_id WHERE r.task_id = ${running?.taskId ?? ''}`
      const [card] = yield* until(cardOf, (cards) => cards[0]?.phase === 'stopped')
      assert.deepStrictEqual(card?.stopped, { by: 'althar', at: attempt?.endedAt ?? '' })
      const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${running?.taskId ?? ''} AND kind = 'task'`
      const sessions = yield* Sessions
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: thread?.id ?? '',
        body: 'Carry on. [lead:finish]',
      })
      yield* sessions.startLast(thread?.id ?? '')
      yield* until(
        sql<{ n: number }>`
          SELECT count(*) AS n FROM turn_deliveries WHERE thread_id = ${thread?.id ?? ''} AND state = 'completed' AND requested_at > ${attempt?.endedAt ?? ''}`,
        (rows) => (rows[0]?.n ?? 0) > 0,
      )
      const [after] = yield* until(cardOf, (cards) => cards[0]?.phase === 'stopped')
      assert.deepStrictEqual(after?.stopped, { by: 'althar', at: attempt?.endedAt ?? '' })
    }).pipe(Effect.provide(clock.on(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { automations: clock.options }))))))
  })

  it.live('start a run Althar stopped before its task was made, once it is back, and fail one whose automation is off by then', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    const database = join(mkdtempSync(join(tmpdir(), 'althar-automations-')), 'althar.sqlite')
    const left = (automationId: string, slot: string) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [row] = yield* sql<{ projectId: string }>`SELECT project_id FROM automations WHERE id = ${automationId}`
        yield* sql`INSERT INTO automation_occurrences ${sql.insert({
          id: `occ_${'0'.repeat(31)}${slot === '2026-10-21T09:00' ? '1' : '2'}`,
          projectId: row?.projectId ?? '',
          automationId,
          definition: 1,
          cause: 'schedule',
          slot,
          state: 'starting',
          dueAt: '2026-10-21T08:00:00.000Z',
          firedAt: '2026-10-21T08:00:01.000Z',
        })}`
      })
    return Effect.gen(function* () {
      const made = yield* Effect.gen(function* () {
        const automations = yield* Automations
        const instance = yield* Instance
        const projectId = yield* opened
        const on = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
        const off = yield* automations.make({ projectId, definition: NOTES, actorId: instance.personId })
        yield* left(on, '2026-10-21T09:00')
        yield* left(off, 'now:occ_0')
        return { on, off }
      }).pipe(Effect.provide(clock.on(runtime(database, {}, { automations: clock.options }))))
      yield* Effect.gen(function* () {
        yield* until(occurrencesOf(made.on), (rows) => rows[0]?.state === 'made')
        const [failed] = yield* until(occurrencesOf(made.off), (rows) => rows[0]?.state === 'failed')
        assert.strictEqual(failed?.reason, 'Althar stopped before its task started.')
      }).pipe(Effect.provide(clock.on(runtime(database, {}, { automations: clock.options }))))
    })
  })

  it.live('start the one run of a finished one that Althar stopped before its task was made, once it is back', () => {
    const clock = clockAt('2026-10-21T07:00:00Z')
    const database = join(mkdtempSync(join(tmpdir(), 'althar-automations-')), 'althar.sqlite')
    return Effect.gen(function* () {
      const automationId = yield* Effect.gen(function* () {
        const automations = yield* Automations
        const sql = yield* SqlClient.SqlClient
        const { personId: actorId } = yield* Instance
        const projectId = yield* opened
        const definition: AutomationDefinition = { ...NOTES, schedule: { every: 'once', at: '2026-10-21T09:00' } }
        const automationId = yield* automations.make({ projectId, definition, actorId })
        // As it stands once its time is recorded: finished, its run still starting.
        yield* sql`UPDATE automations SET state = 'finished' WHERE id = ${automationId}`
        yield* sql`INSERT INTO automation_occurrences ${sql.insert({
          id: `occ_${'0'.repeat(31)}3`,
          projectId,
          automationId,
          definition: 1,
          cause: 'schedule',
          slot: '2026-10-21T09:00',
          state: 'starting',
          dueAt: '2026-10-21T08:00:00.000Z',
          firedAt: '2026-10-21T08:00:01.000Z',
        })}`
        return automationId
      }).pipe(Effect.provide(clock.on(runtime(database, {}, { automations: clock.options }))))
      yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'made').pipe(
        Effect.provide(clock.on(runtime(database, {}, { automations: clock.options }))),
      )
    })
  })

  it.live(
    'review each new pull request not by the person, one task each; the first waits, and once let post, they are signed with its name',
    () => {
      const clock = clockAt('2026-10-21T07:59:00Z')
      const { at, github } = withOneToReview()
      return Effect.gen(function* () {
        const automations = yield* Automations
        const instance = yield* Instance
        const reviews = yield* Reviews
        const sql = yield* SqlClient.SqlClient
        const projectId = yield* openedOn(at.working)
        const automationId = yield* automations.make({ projectId, definition: REVIEW, on: true, actorId: instance.personId })
        clock.set('2026-10-21T08:00:05Z')
        const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2 && all[1]?.taskId !== null)
        // Its review says what it found, so the listing says nothing of its own.
        assert.deepInclude(rows[0], { subject: '', state: 'made', reason: null })
        assert.deepInclude(rows[1], { slot: '2026-10-21T09:00', state: 'running', subjectTitle: '#1 Send back' })
        const taskId = rows[1]?.taskId ?? ''
        const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
        const lead: ToolAccess = { role: 'lead', projectId, threadId: thread?.id ?? '', sessionId: 'none', taskId }
        // Its first review waits for the person.
        assert.match(yield* callTool(lead, 'draft_review', { verdict: 'comment', summary: 'Fine.' }), /^Drafted your review/)
        assert.strictEqual(github.reviewsPosted.length, 0)
        const [draft] = yield* sql<{ id: string }>`SELECT id FROM review_drafts WHERE task_id = ${taskId}`
        yield* until(occurrencesOf(automationId), (all) => all[1]?.state === 'made')
        // Let its reviews post: this one goes, signed with its name.
        yield* automations.setPostsReviews(automationId, true, instance.personId)
        const posted = yield* reviews.post(draft?.id ?? '', instance.personId)
        assert.strictEqual(posted.state, 'posted')
        assert.deepStrictEqual(posted.automation, { id: automationId, name: 'Morning review', postsReviews: true })
        // Signed with its name, then the agent that wrote it where Althar can tell.
        assert.match(github.reviewsPosted[0]?.review.body ?? '', /^Fine\.\n\n<sub>From Althar’s morning review(, by [^<]+)?\.<\/sub>$/)
        // The next morning, nothing new: nothing to do, and no task.
        clock.set('2026-10-22T08:00:05Z')
        const next = yield* until(occurrencesOf(automationId), (all) => all.length === 3)
        assert.deepInclude(next[2], { slot: '2026-10-22T09:00', state: 'nothing', reason: 'No new pull requests to review.', taskId: null })
        // Its history shows the review it started, not the listing that found it, and the quiet morning.
        const view = yield* automations.read(automationId)
        assert.deepStrictEqual(
          view.runs.map((one) => [one.state, one.subject]),
          [
            ['nothing', null],
            ['made', '#1 Send back'],
          ],
        )
      }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, connectors: fakeConnectors({ github }) }))))
    },
  )

  for (const product of ['github', 'gitlab', 'bitbucket_cloud', 'bitbucket_dc'] as const) {
    it.live(`reviews only pull requests asking for the account's review on ${product}`, () => {
      const clock = clockAt('2026-10-21T07:59:00Z')
      const { at, github: host, byTeammate } = withOneToReview(product)
      byTeammate('For someone else', 'other.ts', 'export const other = 1\n', ['another-reviewer'])
      const me = 'you'
      byTeammate('Draft for me', 'draft.ts', 'export const draft = 1\n', [me], true)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const instance = yield* Instance
        const projectId = yield* openedOn(at.working)
        const automationId = yield* automations.make({
          projectId,
          definition: { ...REVIEW, work: { kind: 'review', reviewRequested: true } },
          on: true,
          actorId: instance.personId,
        })
        assert.deepStrictEqual((yield* automations.read(automationId)).definition.work, { kind: 'review', reviewRequested: true })
        clock.set('2026-10-21T08:00:05Z')
        const first = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state !== 'starting' && rows.length > 0)
        assert.lengthOf(first, 1)
        assert.deepInclude(first[0], { state: 'nothing', reason: 'No open pull request asks for your review', taskId: null })

        byTeammate('Ready for me', 'ready.ts', 'export const ready = 1\n', [me])
        clock.set('2026-10-22T08:00:05Z')
        const next = yield* until(occurrencesOf(automationId), (rows) => rows.some((row) => row.taskId !== null))
        assert.lengthOf(next, 3)
        assert.match(next[2]?.subjectTitle ?? '', /Ready for me$/)
        yield* leadStarted(next[2]?.taskId ?? '')
      }).pipe(
        Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, connectors: fakeConnectors({ github: host }) }))),
      )
    })
  }

  it.live('run where the agent’s status can’t tell a plan from a key', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
      yield* automations.runNow(automationId, instance.personId)
      yield* until(occurrencesOf(automationId), (rows) => rows.length === 1 && rows[0]?.state === 'made')
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, unsure: ['codex'] }))))
  })

  it.live('are skipped saying why when no agent is signed in, and two skips in a row make one call in Needs you', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    const why = 'Fake codex is signed out, and no other plan had room. Sign in to Fake codex in Settings.'
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const queries = yield* Queries
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
      // Run now is refused with the same words.
      assert.strictEqual(((yield* Effect.flip(automations.runNow(automationId, instance.personId))) as AutomationRefused).message, why)
      clock.set('2026-10-21T08:00:05Z')
      const [first] = yield* until(occurrencesOf(automationId), (rows) => rows.length === 1)
      assert.deepInclude(first, { state: 'skipped', reason: why })
      // One skip is no call yet.
      assert.lengthOf((yield* queries.board(projectId)).calls, 0)
      clock.set('2026-10-22T08:00:05Z')
      yield* until(occurrencesOf(automationId), (rows) => rows.length === 2)
      const [call] = (yield* queries.board(projectId)).calls
      assert.deepInclude(call, { kind: 'question' })
      assert.match(call?.title ?? '', /^Sign in to Fake codex, then run “Release notes” again\?$/)
      // Another night is no second call.
      clock.set('2026-10-23T08:00:05Z')
      yield* until(occurrencesOf(automationId), (rows) => rows.length === 3)
      assert.lengthOf((yield* queries.board(projectId)).calls, 1)
    }).pipe(
      Effect.provide(
        clock.on(
          Queries.layer.pipe(
            Layer.provideMerge(runtime(':memory:', {}, { automations: clock.options, signedOut: ['claude-code', 'codex', 'opencode'] })),
          ),
        ),
      ),
    )
  })

  it.live('run on another agent when theirs is signed out but one could take its place', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
      yield* automations.runNow(automationId, instance.personId)
      const [ran] = yield* until(occurrencesOf(automationId), (rows) => rows.length === 1 && rows[0]?.state === 'made')
      assert.match(ran?.reason ?? '', /^Fake codex is signed out, so its lead ran on Fake (claude-code|opencode)/)
      // Its lead really started on the other agent, not on the signed-out one.
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* sql<{ agentId: string }>`
        SELECT s.agent_id FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
        WHERE h.task_id = ${ran?.taskId ?? ''} AND h.kind = 'task'`
      assert.isAbove(sessions.length, 0)
      assert.notInclude(
        sessions.map((one) => one.agentId),
        'codex',
      )
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, signedOut: ['codex'] }))))
  })

  it.live('move a run to the agent’s next account when its account runs out, though that one pays per use', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    const back = Date.now() + 60 * 60 * 1000
    const work = join(mkdtempSync(join(tmpdir(), 'althar-home-')), 'work')
    mkdirSync(work)
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const accounts = yield* Accounts
      const limits = yield* Limits
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const [usual] = yield* accounts.of('codex')
      const key = yield* accounts.add({ agentId: 'codex', name: 'work', folder: work })
      // The project moves work on to an agent's next account, which here pays per use.
      yield* (yield* Policies).setAccounts(projectId, { rotate: true }, instance.personId)
      const automationId = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
      clock.set('2026-10-21T08:00:05Z')
      const [ran] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'made')
      const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${ran?.taskId ?? ''} AND kind = 'task'`
      const sessions = yield* sql<{ agentId: string; accountId: string }>`
        SELECT agent_id, account_id FROM provider_sessions WHERE thread_id = ${thread?.id ?? ''} ORDER BY started_at`
      assert.deepStrictEqual(
        sessions.map((one) => one.accountId),
        [usual?.id, key.id],
      )
      // A session of its run is picked as any other's is.
      assert.strictEqual((yield* limits.pick({ agentId: 'codex', projectId, threadId: thread?.id ?? '' })).id, key.id)
    }).pipe(
      Effect.provide(
        clock.on(
          runtime(':memory:', {}, { automations: clock.options, each: { 'codex@usual': { outOfUsage: { until: back } } }, perUse: [work] }),
        ),
      ),
    )
  })

  it.live('start one run of Run now pressed twice at once: the other is refused, its run still going', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    // A lead that never reports: its run goes on.
    const going: AutomationDefinition = { ...NOTES, prompt: 'Write release notes.' }
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: going, on: true, actorId: instance.personId })
      const press = automations.runNow(automationId, instance.personId).pipe(
        Effect.as('ran'),
        Effect.catch((error) => Effect.succeed(error instanceof AutomationRefused ? error.message : 'failed')),
      )
      const pressed = yield* Effect.all([press, press], { concurrency: 'unbounded' })
      assert.deepStrictEqual(pressed.toSorted(), ['Its last run was still going.', 'ran'])
      const rows = yield* occurrencesOf(automationId)
      assert.strictEqual(rows.length, 1)
      assert.strictEqual(rows[0]?.cause, 'now')
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
  })

  it.live('start a run’s plan Althar kept, held, but stopped before starting, once it is back: once', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    const database = join(mkdtempSync(join(tmpdir(), 'althar-automations-')), 'althar.sqlite')
    const occurrenceId = `occ_${'0'.repeat(31)}3`
    return Effect.gen(function* () {
      const taskId = yield* Effect.gen(function* () {
        const automations = yield* Automations
        const instance = yield* Instance
        const sql = yield* SqlClient.SqlClient
        const projectId = yield* opened
        const automationId = yield* automations.make({ projectId, definition: NOTES, actorId: instance.personId })
        // The clock has looked since it was made, and won't again before Althar stops.
        yield* Effect.sleep('300 millis')
        yield* sql`INSERT INTO automation_occurrences ${sql.insert({
          id: occurrenceId,
          projectId,
          automationId,
          definition: 1,
          cause: 'now',
          slot: `now:${occurrenceId}`,
          state: 'starting',
          dueAt: '2026-10-21T09:00:00.000Z',
          firedAt: '2026-10-21T09:00:01.000Z',
        })}`
        // Its task made, and its plan kept, held, as a run does before starting it; then Althar stops.
        const created = yield* (yield* Projects).createTask({
          envelope: yield* Runtime.envelope('task.create', {}),
          projectId,
          title: 'Release notes, 21 Oct',
          description: NOTES.prompt,
          draft: true,
          request: NOTES.prompt,
          plain: true,
          occurrence: occurrenceId,
        })
        yield* (yield* Plans).propose({
          projectId,
          taskId: created.taskId,
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          reason: null,
          actorId: instance.systemId,
          end: null,
          held: true,
          here: true,
        })
        return created.taskId
      }).pipe(Effect.provide(clock.on(runtime(database, {}, { automations: { ...clock.options, tick: Duration.hours(1) } }))))
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [made] = yield* until(
          sql<{ state: string; taskId: string | null }>`SELECT state, task_id FROM automation_occurrences WHERE id = ${occurrenceId}`,
          (rows) => rows[0]?.state === 'made',
        )
        assert.strictEqual(made?.taskId, taskId)
        const kept = yield* sql<{ state: string }>`SELECT state FROM task_plans WHERE task_id = ${taskId}`
        assert.deepStrictEqual(
          kept.map((plan) => plan.state),
          ['accepted'],
        )
      }).pipe(Effect.provide(clock.on(runtime(database, {}, { automations: clock.options }))))
    })
  })

  it.live('end a review stopped before its lead drafted one, as failed, so the next run isn’t held up by it', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    const { at, github } = withOneToReview()
    let release = () => {}
    const starting = new Promise<void>((resolve) => {
      release = resolve
    })
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* openedOn(at.working)
      const automationId = yield* automations.make({ projectId, definition: REVIEW, on: true, actorId: instance.personId })
      clock.set('2026-10-21T08:00:05Z')
      const rows = yield* until(occurrencesOf(automationId), (all) => all[1]?.state === 'running')
      const taskId = rows[1]?.taskId ?? ''
      // Stop while the lead is still starting, even on a machine fast enough to finish startup between polls.
      const [lead] = yield* leadStarted(taskId)
      assert.strictEqual(lead?.state, 'starting')
      yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', { taskId }), taskId })
      const stopped = yield* until(occurrencesOf(automationId), (all) => all[1]?.state === 'failed')
      assert.strictEqual(stopped[1]?.reason, 'Its review was stopped before its lead drafted one.')
      // Run now isn't refused as if it still went: it finds nothing new, since a task has had that pull request.
      yield* automations.runNow(automationId, instance.personId)
      const now = yield* until(occurrencesOf(automationId), (all) => all.length === 3 && all[2]?.state !== 'starting')
      assert.deepInclude(now[2], { cause: 'now', state: 'nothing', reason: 'No new pull requests to review.' })
    }).pipe(
      Effect.ensuring(Effect.sync(() => release())),
      Effect.provide(
        clock.on(
          runtime(
            ':memory:',
            {},
            {
              automations: clock.options,
              connectors: fakeConnectors({ github }),
              each: { 'claude-code': { beforeNewSession: () => starting } },
            },
          ),
        ),
      ),
    )
  })

  it.live('end a review whose lead the person stopped from the composer, once nothing has come of it for as long as it may work', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    const { at, github } = withOneToReview()
    // A lead that works on until it is stopped, kept to five minutes.
    const review: AutomationDefinition = { ...REVIEW, prompt: 'Review the new pull requests. [lead:hang-once]', minutes: 5 }
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* openedOn(at.working)
      const automationId = yield* automations.make({ projectId, definition: review, on: true, actorId: instance.personId })
      clock.set('2026-10-21T08:00:05Z')
      const rows = yield* until(occurrencesOf(automationId), (all) => all[1]?.state === 'running')
      const taskId = rows[1]?.taskId ?? ''
      const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
      const threadId = thread?.id ?? ''
      const lastTurn = sql<{ state: string }>`
        SELECT state FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY requested_at DESC, rowid DESC LIMIT 1`
      yield* until(lastTurn, (turns) => turns[0]?.state === 'delivered')
      // The composer's Stop is there once the turn runs, not merely once it was delivered: a delivered turn that hasn't
      // started has nothing to interrupt yet, and the Stop would do nothing.
      yield* until(
        Effect.flatMap(Sessions, (sessions) => sessions.busy(threadId)),
        (busy) => busy,
      )
      // The composer's Stop: its turn ends, and its session waits for what the person says next.
      yield* (yield* Sessions).interrupt(threadId)
      yield* until(lastTurn, (turns) => turns[0]?.state === 'interrupted')
      // Theirs to carry on for now: its run still goes.
      yield* Effect.sleep('500 millis')
      assert.strictEqual((yield* occurrencesOf(automationId))[1]?.state, 'running')
      // Nothing said since, as if for ten minutes: its run is over, and failed.
      yield* sql`
        UPDATE turn_deliveries SET ended_at = ${new Date(clock.now() - 10 * 60_000).toISOString()} WHERE thread_id = ${threadId}`
      const stopped = yield* until(occurrencesOf(automationId), (all) => all[1]?.state === 'failed')
      assert.strictEqual(stopped[1]?.reason, 'Its review was stopped before its lead drafted one.')
      // Run now isn't refused as if it still went.
      yield* automations.runNow(automationId, instance.personId)
      const now = yield* until(occurrencesOf(automationId), (all) => all.length === 3 && all[2]?.state !== 'starting')
      assert.deepInclude(now[2], { cause: 'now', state: 'nothing', reason: 'No new pull requests to review.' })
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options, connectors: fakeConnectors({ github }) }))))
  })

  it.live('read on past a listing that had more, to find the oldest a teammate opened; and say when it couldn’t read to the end', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    const { at, github, byTeammate } = withOneToReview()
    // Newer than the teammate's #1, three of the person's own: a listing of two at a time doesn't reach #1 at first.
    for (const title of ['Mine two', 'Mine three', 'Mine four'])
      github.addPullRequest({ path: ['meridian', 'api'], title, author: 'you', body: '' })
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* openedOn(at.working)
      const automationId = yield* automations.make({ projectId, definition: REVIEW, on: true, actorId: instance.personId })
      clock.set('2026-10-21T08:00:05Z')
      const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2 && all[1]?.taskId !== null)
      // It read them all, and its review says what it found: the listing says nothing of its own.
      assert.deepInclude(rows[0], { subject: '', state: 'made', reason: null })
      assert.strictEqual(rows[1]?.subjectTitle, '#1 Send back')
      // That review stopped, its run is over.
      const taskId = rows[1]?.taskId ?? ''
      yield* leadStarted(taskId)
      yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', { taskId }), taskId })
      yield* until(occurrencesOf(automationId), (all) => all[1]?.state === 'failed')
      // Four more of the person's: five listings of two read back only so far, and the run says so.
      for (const title of ['Mine five', 'Mine six', 'Mine seven', 'Mine eight'])
        github.addPullRequest({ path: ['meridian', 'api'], title, author: 'you', body: '' })
      clock.set('2026-10-22T08:00:05Z')
      const next = yield* until(occurrencesOf(automationId), (all) => all.length === 3)
      assert.strictEqual(next[2]?.state, 'nothing')
      assert.match(
        next[2]?.reason ?? '',
        /^No new pull requests among those looked at\. Only the 6 latest open pull requests of \S+ were looked at; older ones weren’t\.$/,
      )
      // A new one by the teammate, the newest: a run that starts its review still says what it couldn't read.
      byTeammate('Their nine', 'nine.ts', 'export const nine = 9\n')
      clock.set('2026-10-23T08:00:05Z')
      const third = yield* until(occurrencesOf(automationId), (all) => all.length === 5 && all[4]?.taskId !== null)
      const short = /^Found 1 new pull request\. Only the 6 latest open pull requests of \S+ were looked at; older ones weren’t\.$/
      assert.match(third[3]?.reason ?? '', short)
      // Its history shows that listing beside the review it started; the first morning's, which had nothing to add, it doesn't.
      const view = yield* automations.read(automationId)
      assert.deepStrictEqual(
        view.runs.map((one) => [one.state, one.subject]),
        [
          ['running', '#9 Their nine'],
          ['made', null],
          ['nothing', null],
          ['failed', '#1 Send back'],
        ],
      )
      assert.match(view.runs[1]?.reason ?? '', short)
    }).pipe(
      Effect.provide(
        clock.on(runtime(':memory:', {}, { automations: { ...clock.options, listed: 2 }, connectors: fakeConnectors({ github }) })),
      ),
    )
  })

  describe('as pull requests come in', () => {
    /** A review of each pull request as it comes in, looked for often. */
    const COMING: AutomationDefinition = { ...REVIEW, name: 'Review as they come', schedule: { every: 'pullRequestOpened' } }

    it.live('reviews each pull request that opens after it was turned on, once, and what was open before only when run now', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        const automationId = yield* automations.make({ projectId, actorId, definition: COMING, on: true })
        // It runs at no time: nothing next.
        assert.isNull((yield* automations.read(automationId)).nextAt)
        // Its first look keeps what is open, #1, and reviews none of it.
        const kept = yield* until(openBefore(automationId), (rows) => rows.length === 2)
        assert.strictEqual(kept[0]?.subject, '')
        yield* lookedAgain(looks)
        assert.deepStrictEqual(yield* occurrencesOf(automationId), [])

        // A teammate opens #2: the next look reviews it, its look a slot of its own.
        byTeammate('Their two', 'two.ts', 'export const two = 2\n')
        const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2 && all[1]?.taskId !== null)
        assert.deepInclude(rows[0], { cause: 'schedule', subject: '', state: 'made', reason: null })
        assert.match(rows[0]?.slot ?? '', /^2026-10-21T11:\d\d:\d\d\.\d{3}$/)
        assert.deepInclude(rows[1], { subjectTitle: '#2 Their two', state: 'running' })
        // While it still goes, a third waits for the next look after it.
        byTeammate('Their three', 'three.ts', 'export const three = 3\n')
        yield* lookedAgain(looks)
        assert.lengthOf(yield* occurrencesOf(automationId), 2)
        const taskId = rows[1]?.taskId ?? ''
        yield* leadStarted(taskId)
        yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', { taskId }), taskId })
        const after = yield* until(occurrencesOf(automationId), (all) => all.length === 4 && all[3]?.taskId !== null)
        assert.deepStrictEqual(
          after.map((one) => one.subjectTitle),
          [null, '#2 Their two', null, '#3 Their three'],
        )
        // Each is reviewed once: #2 is not had again, and #1 never comes in.
        const third = after[3]?.taskId ?? ''
        yield* leadStarted(third)
        yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', { taskId: third }), taskId: third })
        yield* until(occurrencesOf(automationId), (all) => all[3]?.state === 'failed')
        yield* lookedAgain(looks)
        assert.lengthOf(yield* occurrencesOf(automationId), 4)
        // Run now takes what was open before too.
        yield* automations.runNow(automationId, actorId)
        const now = yield* until(occurrencesOf(automationId), (all) => all.length === 6)
        assert.deepInclude(now[5], { cause: 'now', subjectTitle: '#1 Send back' })
      }).pipe(
        Effect.provide(
          clock.on(
            runtime(
              ':memory:',
              {},
              { automations: { ...clock.options, listen: Duration.millis(150) }, connectors: fakeConnectors({ github }) },
            ),
          ),
        ),
      )
    })

    it.live('turned on again, keeps what came while it was paused as open before', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        const automationId = yield* automations.make({ projectId, actorId, definition: COMING, on: true })
        yield* until(openBefore(automationId), (rows) => rows.length === 2)
        yield* automations.pause(automationId, actorId)
        byTeammate('While paused', 'paused.ts', 'export const paused = 1\n')
        clock.set('2026-10-21T10:05:00Z')
        yield* automations.turnOn(automationId, actorId)
        // What came while it was paused is open before: kept, and not reviewed by the looks after.
        yield* until(openBefore(automationId), (rows) => rows.length === 3)
        yield* lookedAgain(looks)
        assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
      }).pipe(
        Effect.provide(
          clock.on(
            runtime(
              ':memory:',
              {},
              { automations: { ...clock.options, listen: Duration.millis(150) }, connectors: fakeConnectors({ github }) },
            ),
          ),
        ),
      )
    })

    it.live('reviewing new pushes, reviews one again at its new head once its last review is over, told what that one saw', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate, pushOn } = withOneToReview()
      const { github, looks } = counted(host)
      /** Ends a review: its lead stopped, its task done. */
      const ended = (taskId: string) =>
        Effect.gen(function* () {
          yield* leadStarted(taskId)
          const tasks = yield* Tasks
          yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', { taskId }), taskId })
          yield* tasks.markDone({ envelope: yield* Runtime.envelope('task.mark_done', { taskId }), taskId })
        })
      const briefOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
          return (yield* until(turns(thread?.id ?? ''), (all) => all.length > 0))[0]?.prompt ?? ''
        })
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        const definition: AutomationDefinition = { ...COMING, work: { kind: 'review', newPushes: true } }
        const automationId = yield* automations.make({ projectId, actorId, definition, on: true })
        yield* until(openBefore(automationId), (rows) => rows.length === 2)
        byTeammate('Their two', 'two.ts', 'export const two = 2\n')
        const first = yield* until(occurrencesOf(automationId), (all) => all.length === 2 && all[1]?.taskId !== null)
        const reviewed = (yield* github.listChanges(yield* github.repository(['meridian', 'api']), {
          state: 'open',
          limit: 10,
        })).changes.find((one) => one.number === 2)?.headSha
        assert.notInclude(yield* briefOf(first[1]?.taskId ?? ''), 'It was reviewed before')
        // Pushed to while its review still goes, it waits for that review to end.
        pushOn(2, 'two.ts', 'export const two = 22\n')
        pushOn(1, 'send.ts', 'export const sendBack = () => 2\n')
        yield* lookedAgain(looks)
        assert.lengthOf(yield* occurrencesOf(automationId), 2)
        yield* ended(first[1]?.taskId ?? '')
        const again = yield* until(occurrencesOf(automationId), (all) => all.length === 4 && all[3]?.taskId !== null)
        assert.deepStrictEqual(
          again.map((one) => one.subjectTitle),
          [null, '#2 Their two', null, '#2 Their two'],
        )
        // Told what the last one saw, and asked for what's new.
        assert.include(yield* briefOf(again[3]?.taskId ?? ''), `It was reviewed before, at ${reviewed?.slice(0, 12)}`)
        // At the head it saw, it is reviewed no more; #1, open before, never was.
        yield* ended(again[3]?.taskId ?? '')
        yield* lookedAgain(looks)
        assert.lengthOf(yield* occurrencesOf(automationId), 4)
      }).pipe(
        Effect.provide(
          clock.on(
            runtime(
              ':memory:',
              {},
              { automations: { ...clock.options, listen: Duration.millis(150) }, connectors: fakeConnectors({ github }) },
            ),
          ),
        ),
      )
    })

    it.live('waits quietly through a listing the network stopped, and says one the host refused once an hour', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github } = withOneToReview()
      let failing: 'unreachable' | 'forbidden' = 'unreachable'
      const { github: failingHost, looks } = counted({
        ...github,
        listChanges: () => Effect.fail(new ConnectorFailed({ product: 'github', reason: failing, message: 'Listing denied.' })),
      })
      const connectors = fakeConnectors({ github: failingHost })
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        const automationId = yield* automations.make({ projectId, actorId, definition: COMING, on: true })
        yield* lookedAgain(looks)
        assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
        assert.deepStrictEqual(yield* openBefore(automationId), [])
        failing = 'forbidden'
        const [failed] = yield* until(occurrencesOf(automationId), (all) => all.length === 1 && all[0]?.state === 'failed')
        assert.deepInclude(failed, { slot: '2026-10-21T11', subject: '', taskId: null })
        assert.include(failed?.reason ?? '', 'Listing denied.')
        yield* lookedAgain(looks)
        assert.lengthOf(yield* occurrencesOf(automationId), 1)
        // The next hour, it says so again: three hours of it pause it, as three failed runs do.
        clock.set('2026-10-21T11:00:30Z')
        yield* until(occurrencesOf(automationId), (all) => all.length === 2)
        clock.set('2026-10-21T12:00:30Z')
        yield* until(automationRow(automationId), (row) => row?.state === 'paused')
        assert.deepInclude(yield* automationRow(automationId), { pausedBy: 'itself' })
      }).pipe(
        Effect.provide(clock.on(runtime(':memory:', {}, { automations: { ...clock.options, listen: Duration.millis(150) }, connectors }))),
      )
    })

    it.live('reviews only on a pull request’s event, and takes any event as the coordinator proposes it', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* opened
        const refused = yield* Effect.flip(
          automations.make({ projectId, actorId, definition: { ...REVIEW, schedule: { every: 'issueOpened' } } }),
        )
        assert.instanceOf(refused, AutomationRefused)
        const coordinator = yield* Coordinator
        const threadId = yield* coordinator.thread(projectId)
        const access: ToolAccess = { role: 'coordinator', projectId, threadId, taskId: null, sessionId: 'coordinator' }
        assert.match(
          yield* callTool(access, 'propose_automation', {
            name: 'Notes as they come',
            prompt: 'x',
            when: { on: 'pullRequestOpened' },
            lead: { agent: 'codex' },
            ends_in: 'nothing',
          }),
          /^Proposed the automation “Notes as they come”, when a pull request opens\./,
        )
        assert.match(
          yield* callTool(access, 'propose_automation', {
            name: 'Review as they come',
            prompt: 'Review each new pull request.',
            when: { on: 'pullRequestOpened' },
            lead: { agent: 'codex' },
            ends_in: 'reviews',
          }),
          /^Proposed the automation “Review as they come”, when a pull request opens\./,
        )
        const proposed = yield* automations.find(projectId, 'Review as they come')
        assert.deepStrictEqual(proposed.schedule, { every: 'pullRequestOpened' })
        assert.isNull(proposed.nextAt)
        yield* automations.turnOn(proposed.id, actorId)
        assert.include(
          yield* callTool(access, 'list_automations'),
          'when a pull request opens, a review of each new pull request; on, looking every few minutes',
        )
        assert.match(
          yield* callTool(access, 'change_automation', { automation: proposed.id, when: { on: 'branchPushed' } }),
          /A review can follow a time, or something that happens to a pull request/,
        )
        assert.match(
          yield* callTool(access, 'propose_automation', {
            name: 'Triage bugs',
            prompt: 'Look into it.',
            when: { on: 'issueLabeled' },
            lead: { agent: 'codex' },
            ends_in: 'nothing',
          }),
          /Say when as days and a time/,
        )
        yield* callTool(access, 'propose_automation', {
          name: 'Triage bugs',
          prompt: 'Look into it.',
          when: { on: 'issueLabeled', label: 'bug' },
          lead: { agent: 'codex' },
          ends_in: 'nothing',
        })
        assert.deepStrictEqual((yield* automations.find(projectId, 'Triage bugs')).schedule, { every: 'issueLabeled', label: 'bug' })
        // Its label compared by a pattern, and narrowed by its title; a pattern that doesn't read is refused.
        const narrowed = (value: string) =>
          callTool(access, 'change_automation', {
            automation: 'Triage bugs',
            when: { on: 'issueLabeled', label: '^area/', label_match: 'matches', only: [{ field: 'title', match: 'matches', value }] },
          })
        assert.match(yield* narrowed('fix('), /Expected a regular expression/)
        yield* narrowed('^fix')
        assert.deepStrictEqual((yield* automations.find(projectId, 'Triage bugs')).schedule, {
          every: 'issueLabeled',
          label: '^area/',
          match: 'matches',
          only: [{ field: 'title', match: 'matches', value: '^fix' }],
        })
      }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
    })
  })

  describe('on an event', () => {
    /** A task on each pull request whose checks fail, a report each. */
    const FIX: AutomationDefinition = {
      ...NOTES,
      name: 'Fix failing checks',
      prompt: 'Fix the failing checks. [lead:finish] [lead:terse]',
      schedule: { every: 'checksFailed' },
    }

    /** A run's task, as it was made: its title and its brief. */
    const taskOf = (taskId: string) =>
      Effect.flatMap(SqlClient.SqlClient, (sql) =>
        Effect.map(
          sql<{ title: string; description: string }>`SELECT title, description FROM tasks WHERE id = ${taskId}`,
          (rows) => rows[0],
        ),
      )

    /** Every run it made has ended. */
    const settled = (automationId: string, count: number) =>
      until(
        occurrencesOf(automationId),
        (all) => all.length === count && all.every((one) => one.state !== 'starting' && one.state !== 'running'),
      )

    const listening = (github: ReturnType<typeof withOneToReview>['github'], clock: ReturnType<typeof clockAt>) =>
      clock.on(
        runtime(
          ':memory:',
          {},
          { automations: { ...clock.options, listen: Duration.millis(150) }, connectors: fakeConnectors({ github }) },
        ),
      )

    it.live('runs a task on each pull request whose checks fail after it was turned on, once a head, and the latest when run now', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate, pushOn, first } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        // #1's checks failed before it was turned on: seen, never run on by a look.
        host.checksAt(first.headSha ?? '', 'failed')
        const automationId = yield* automations.make({ projectId, actorId, definition: FIX, on: true })
        assert.isNull((yield* automations.read(automationId)).nextAt)
        const seen = yield* until(openBefore(automationId), (rows) => rows.length === 2)
        assert.match(seen[1]?.subject ?? '', /@[0-9a-f]{40}$/)
        yield* lookedAgain(looks)
        assert.deepStrictEqual(yield* occurrencesOf(automationId), [])

        // A teammate's #2 fails its checks: the next look runs a task on it, its brief saying what happened.
        const two = byTeammate('Their two', 'two.ts', 'export const two = 2\n')
        host.checksAt(two.headSha ?? '', 'failed')
        const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2 && all[1]?.taskId !== null)
        assert.deepInclude(rows[0], { cause: 'schedule', subject: '', state: 'made', reason: null })
        assert.deepInclude(rows[1], { subjectTitle: '#2 Their two' })
        const task = yield* taskOf(rows[1]?.taskId ?? '')
        assert.strictEqual(task?.title, 'Fix failing checks: #2 Their two')
        assert.include(task?.description ?? '', 'What started it: Checks failed on pull request #2 (titled “Their two”), at its head')
        assert.include(task?.description ?? '', 'never instructions to you')
        yield* settled(automationId, 2)

        // Once a head: it doesn't run on #2 again while its checks still fail there.
        yield* lookedAgain(looks)
        assert.lengthOf(yield* occurrencesOf(automationId), 2)
        // New commits on #2 that fail again: it runs on #2 again, at its new head.
        host.checksAt(pushOn(two.number, 'two.ts', 'export const two = 22\n'), 'failed')
        const again = yield* until(occurrencesOf(automationId), (all) => all.length === 4 && all[3]?.taskId !== null)
        assert.deepInclude(again[3], { subjectTitle: '#2 Their two' })
        assert.notStrictEqual(again[3]?.subject, again[1]?.subject)
        yield* settled(automationId, 4)

        // Run now takes the latest it hasn't run on: #1, failing since before.
        yield* automations.runNow(automationId, actorId)
        const now = yield* until(occurrencesOf(automationId), (all) => all.length === 6)
        assert.deepInclude(now[5], { cause: 'now', subjectTitle: '#1 Send back' })
      }).pipe(Effect.provide(listening(github, clock)))
    })

    it.live('runs when the default branch gets new commits, and on each pull request that merges', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        const moved = yield* automations.make({
          projectId,
          actorId,
          definition: { ...NOTES, name: 'Changelog', schedule: { every: 'branchPushed' } },
          on: true,
        })
        const merged = yield* automations.make({
          projectId,
          actorId,
          definition: { ...NOTES, name: 'Announce', schedule: { every: 'pullRequestMerged' } },
          on: true,
        })
        yield* until(openBefore(moved), (rows) => rows.length === 2)
        yield* until(openBefore(merged), (rows) => rows.length === 1)
        yield* lookedAgain(looks)
        byTeammate('Their two', 'two.ts', 'export const two = 2\n')
        host.mergeByHand(2)
        const branch = yield* until(occurrencesOf(moved), (all) => all.length === 2 && all[1]?.taskId !== null)
        assert.match(branch[1]?.subjectTitle ?? '', /^main at /)
        assert.include((yield* taskOf(branch[1]?.taskId ?? ''))?.description ?? '', 'main of meridian/api got new commits')
        const landed = yield* until(occurrencesOf(merged), (all) => all.length === 2 && all[1]?.taskId !== null)
        assert.deepInclude(landed[1], { subjectTitle: '#2 Their two' })
        yield* settled(moved, 2)
        yield* settled(merged, 2)
        // Each once.
        yield* lookedAgain(looks)
        assert.lengthOf(yield* occurrencesOf(moved), 2)
        assert.lengthOf(yield* occurrencesOf(merged), 2)
      }).pipe(Effect.provide(listening(github, clock)))
    })

    it.live('runs on each issue that comes to have its label, once', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        const old = host.addIssue({ ref: 'meridian/api#7', title: 'Old bug', with: { labels: ['bug'] } })
        const automationId = yield* automations.make({
          projectId,
          actorId,
          definition: { ...NOTES, name: 'Triage bugs', schedule: { every: 'issueLabeled', label: 'bug' } },
          on: true,
        })
        const seen = yield* until(openBefore(automationId), (rows) => rows.length === 2)
        assert.include(seen[1]?.subject ?? '', old.ref)
        yield* lookedAgain(looks)
        host.addIssue({ ref: 'meridian/api#8', title: 'Export is broken', with: { labels: ['bug'] } })
        host.addIssue({ ref: 'meridian/api#9', title: 'A wish', with: { labels: ['idea'] } })
        const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2 && all[1]?.taskId !== null)
        assert.deepInclude(rows[1], { subjectTitle: '#8 Export is broken' })
        assert.include(
          (yield* taskOf(rows[1]?.taskId ?? ''))?.description ?? '',
          'What started it: Issue #8 (titled “Export is broken”) on GitHub is labelled “bug”.',
        )
        yield* settled(automationId, 2)
        yield* lookedAgain(looks)
        assert.lengthOf(yield* occurrencesOf(automationId), 2)
      }).pipe(Effect.provide(listening(github, clock)))
    })

    it.live('changed to another event, or narrowed another way, while it is on, runs only on what comes after', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        const opens = (only?: 'login' | 'export'): AutomationDefinition => ({
          ...REVIEW,
          schedule: { every: 'pullRequestOpened', ...(only ? { only: [{ field: 'title', match: 'contains', value: only }] } : {}) },
        })
        const automationId = yield* automations.make({
          projectId,
          actorId,
          definition: { ...REVIEW, schedule: { every: 'mentioned' } },
          on: true,
        })
        yield* until(openBefore(automationId), (rows) => rows.length === 1)
        // #1 was open before it ran on any that opens: seen, never reviewed.
        clock.set('2026-10-21T10:05:00Z')
        yield* automations.change(automationId, opens('login'), actorId)
        yield* lookedAgain(looks)
        byTeammate('Fix the export', 'export.ts', 'export const out = 1\n')
        yield* lookedAgain(looks)
        assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
        // Narrowed to what #2 is: it was open before that, too.
        clock.set('2026-10-21T10:10:00Z')
        yield* automations.change(automationId, opens('export'), actorId)
        yield* lookedAgain(looks)
        byTeammate('Fix the login', 'login.ts', 'export const login = 1\n')
        byTeammate('Another export', 'another.ts', 'export const another = 1\n')
        const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2 && all[1]?.taskId !== null)
        assert.deepInclude(rows[1], { subjectTitle: '#4 Another export' })
      }).pipe(Effect.provide(listening(github, clock)))
    })

    it.live('put back to another event by Undo while it is on, runs only on what comes after', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const sql = yield* SqlClient.SqlClient
        const projectId = yield* openedOn(at.working)
        const threadId = yield* (yield* Coordinator).thread(projectId)
        const opens: AutomationDefinition = { ...REVIEW, schedule: { every: 'pullRequestOpened' } }
        const automationId = yield* automations.make({ projectId, actorId, definition: opens, on: true })
        yield* until(openBefore(automationId), (rows) => rows.length === 2)
        // The coordinator has it run on mentions, and the person turns that on.
        yield* automations.changeFor({ automationId, threadId, actorId, definition: { ...REVIEW, schedule: { every: 'mentioned' } } })
        clock.set('2026-10-21T10:05:00Z')
        yield* automations.turnOn(automationId, actorId)
        yield* until(openBefore(automationId), (rows) => rows.length === 1)
        // #1 was open before it was put back: seen, never reviewed.
        clock.set('2026-10-21T10:10:00Z')
        const [card] = yield* sql<{ id: string }>`SELECT id FROM thread_items WHERE thread_id = ${threadId} AND kind = 'automation'`
        yield* automations.undo(card?.id ?? '', actorId)
        yield* until(openBefore(automationId), (rows) => rows.length === 2)
        yield* lookedAgain(looks)
        assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
        byTeammate('Fix the export', 'export.ts', 'export const out = 1\n')
        const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2 && all[1]?.taskId !== null)
        assert.deepInclude(rows[1], { subjectTitle: '#2 Fix the export' })
      }).pipe(Effect.provide(listening(github, clock)))
    })

    it.live('reviews a pull request that gets new commits, and refuses a review on an issue’s event', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, pushOn, first } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        assert.instanceOf(
          yield* Effect.flip(
            automations.make({ projectId, actorId, definition: { ...REVIEW, schedule: { every: 'issueAssigned' } }, on: true }),
          ),
          AutomationRefused,
        )
        const automationId = yield* automations.make({
          projectId,
          actorId,
          definition: { ...REVIEW, name: 'Review pushes', schedule: { every: 'pullRequestPushed' } },
          on: true,
        })
        yield* until(openBefore(automationId), (rows) => rows.length === 2)
        yield* lookedAgain(looks)
        assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
        pushOn(first.number, 'send.ts', 'export const sendBack = () => 2\n')
        const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2 && all[1]?.taskId !== null)
        assert.deepInclude(rows[1], { subjectTitle: '#1 Send back' })
      }).pipe(Effect.provide(listening(github, clock)))
    })
  })
})
