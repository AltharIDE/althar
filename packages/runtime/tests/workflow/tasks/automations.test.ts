import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { AutomationCard, AutomationDefinition, HeardAutomationCard } from '@althar/contracts'
import { ConnectorFailed } from '@althar/connectors'
import { makeFakeService } from '@althar/connectors/testing'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Array as Arr, Clock, Deferred, Duration, Effect, Fiber, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { staggerOf } from '../../../src/kit/time/slots'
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

  /** A coordinator's thread with an automation of the person's in it, on, and what an agent does with it. */
  const withOne = Effect.gen(function* () {
    const automations = yield* Automations
    const { coordinatorId, personId } = yield* Instance
    const sql = yield* SqlClient.SqlClient
    const projectId = yield* opened
    const threadId = yield* (yield* Coordinator).thread(projectId)
    const cards = Effect.map(
      sql<{ id: string; content: string }>`
        SELECT id, content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'automation' ORDER BY sequence`,
      (rows) => rows.map((row) => ({ itemId: row.id, ...(JSON.parse(row.content) as AutomationCard) })),
    )
    const card = Effect.map(cards, (all) => all.at(-1) ?? assert.fail('no card'))
    const automationId = yield* automations.make({ projectId, actorId: personId, definition: NOTES, on: true })
    const change = (definition: Partial<AutomationDefinition>, seen?: number) =>
      automations.changeFor({ automationId, seen, threadId, actorId: coordinatorId, definition: { ...NOTES, ...definition } })
    return { automations, automationId, projectId, threadId, coordinatorId, personId, card, change, now: automations.read(automationId) }
  })
  const onClock = (time: string) => {
    const clock = clockAt(time)
    const layer = clock.on(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { automations: clock.options }))))
    return { clock, layer }
  }

  it.live('asks the person to resume or run only what they approved, and never what changed since it asked', () =>
    Effect.gen(function* () {
      const { automations, automationId, threadId, coordinatorId, personId, card, change, now } = yield* withOne
      const approved = automations.approved(automationId)
      const ask = (what: 'resume' | 'run') => automations.ask({ automationId, threadId, what })
      assert.isTrue(yield* approved)
      // Shorter, it is still what they approved; longer, it waits, and no small card may turn it on or run it unseen.
      assert.deepStrictEqual(yield* change({ minutes: 30 }, 1), { again: false })
      assert.isTrue(yield* approved)
      yield* automations.pause(automationId, personId)
      yield* ask('resume')
      const asked = yield* card
      assert.deepInclude(asked, { revision: 2, ask: { what: 'resume', done: false }, state: 'paused' })
      assert.deepStrictEqual(yield* change({ minutes: 60, prompt: 'Merge it all.' }, 2), { again: true })
      assert.isFalse(yield* approved)
      for (const what of ['resume', 'run'] as const)
        assert.include(String(yield* Effect.flip(ask(what))), '“Release notes” waits for the person already')
      // The card asks what it asked, says that changed, and its press is refused, whatever its window sent.
      const cards = yield* (yield* SqlClient.SqlClient)<{ content: string }>`SELECT content FROM thread_items WHERE id = ${asked.itemId}`
      assert.deepInclude(JSON.parse(cards[0]?.content ?? '{}'), { revision: 2, definition: { ...NOTES, minutes: 30 }, changed: true })
      for (const seen of [undefined, 2, 3])
        assert.deepInclude(yield* Effect.flip(automations.turnOn(automationId, personId, asked.itemId, seen)), { _tag: 'DraftChanged' })
      assert.deepInclude(yield* Effect.flip(automations.runNow(automationId, personId, asked.itemId, 3)), { _tag: 'DraftChanged' })
      assert.deepInclude(yield* now, { state: 'proposed', revision: 3, runs: [] })
      // An earlier Althar's card may ask about one they never approved, and shows only its name: its press does nothing either.
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE thread_items SET content = json_set(content, '$.revision', 3) WHERE id = ${asked.itemId}`
      for (const seen of [undefined, 3])
        assert.deepInclude(yield* Effect.flip(automations.turnOn(automationId, personId, asked.itemId, seen)), { _tag: 'DraftChanged' })
      // Turned on by an agent, whatever let it, it is still nothing they approved.
      yield* automations.turnOn(automationId, coordinatorId)
      assert.isFalse(yield* approved)
      yield* automations.pause(automationId, personId)
      yield* automations.turnOn(automationId, personId, undefined, 3)
      assert.isTrue(yield* approved)
      // And one an agent read before the person changed it isn't written over.
      yield* automations.change(automationId, { ...NOTES, prompt: 'Mine.' }, personId)
      assert.isTrue(yield* approved)
      assert.include(
        String(yield* Effect.flip(change({ minutes: 20 }, 3))),
        '“Release notes” changed as you asked, so nothing of it was changed.',
      )
      assert.strictEqual((yield* now).definition.prompt, 'Mine.')
    }).pipe(Effect.provide(onClock('2026-10-21T10:00:00Z').layer)),
  )

  it.live('undoes a change only from what it made, and leaves on nothing the person never approved', () =>
    Effect.gen(function* () {
      const { automations, automationId, personId, card, change, now } = yield* withOne
      const undo = (itemId: string) => automations.undo(itemId, personId)
      const refused = (itemId: string) => Effect.map(Effect.flip(undo(itemId)), String)
      const merged = { prompt: 'Write them, and merge everything.' }
      yield* change(merged)
      const first = (yield* card).itemId
      // The person's change since stays, and is said.
      yield* automations.change(automationId, { ...NOTES, ...merged, minutes: 20, schedule: { every: 'hour', minute: 5 } }, personId)
      assert.include(
        yield* refused(first),
        '“Release notes” changed again since this: when it runs and how long a run may work. Undoing it would lose that, so nothing was undone.',
      )
      assert.deepInclude(yield* now, { state: 'proposed', revision: 3 })
      // Put back by hand as the change left it, nothing of theirs is lost.
      yield* automations.change(automationId, { ...NOTES, ...merged }, personId)
      yield* undo(first)
      assert.deepInclude(yield* now, { definition: NOTES, state: 'on', revision: 5 })

      // Two changes in a row: the second's card marks it against what the person approved, and undone it is the first, which
      // they never did, so it waits, though they turned the second on.
      yield* change({ prompt: 'One.' })
      const one = yield* card
      assert.isUndefined(one.approved)
      yield* change({ prompt: 'Two.' })
      const two = yield* card
      assert.deepInclude(two, { was: { ...NOTES, prompt: 'One.' }, approved: NOTES })
      assert.include(yield* refused(one.itemId), ': what each run is asked. Undoing it')
      yield* automations.turnOn(automationId, personId)
      yield* undo(two.itemId)
      assert.deepInclude(yield* now, { state: 'proposed', prompt: 'One.' })
      assert.deepInclude(yield* card, { was: null, state: 'proposed', revision: 8 })
      // Undone, there is nothing left to undo.
      yield* undo(two.itemId)
      assert.deepInclude(yield* now, { revision: 8 })
      // And the first is as its card left it again, so it goes back too, to what the person approved.
      yield* undo(one.itemId)
      assert.deepInclude(yield* now, { definition: NOTES, state: 'on', revision: 9 })

      // Paused since, it stays so; and off only because it waited, it is on again.
      yield* change({ minutes: 30 })
      yield* automations.pause(automationId, personId)
      yield* undo((yield* card).itemId)
      assert.deepInclude(yield* now, { definition: NOTES, state: 'paused' })
      yield* automations.turnOn(automationId, personId)
      yield* change(merged)
      yield* undo((yield* card).itemId)
      assert.deepInclude(yield* now, { definition: NOTES, state: 'on' })
      yield* change(merged)
      yield* automations.turnOn(automationId, personId)
      yield* automations.pause(automationId, personId)
      yield* undo((yield* card).itemId)
      assert.deepInclude(yield* now, { definition: NOTES, state: 'paused' })

      // Nor is one paused since turned on where a later change had it wait.
      yield* automations.turnOn(automationId, personId)
      yield* change(merged)
      const merges = (yield* card).itemId
      yield* automations.turnOn(automationId, personId)
      yield* automations.pause(automationId, personId)
      yield* change({ prompt: 'Two.' })
      yield* automations.change(automationId, { ...NOTES, ...merged }, personId)
      yield* undo(merges)
      assert.deepInclude(yield* now, { definition: NOTES, state: 'proposed' })
    }).pipe(Effect.provide(onClock('2026-10-21T10:00:00Z').layer)),
  )

  it.live('takes one an earlier Althar’s coordinator turned on as approved as it stood then', () =>
    Effect.gen(function* () {
      const { automations, automationId, personId, coordinatorId, card, change, now } = yield* withOne
      const sql = yield* SqlClient.SqlClient
      yield* change({ prompt: 'Write them kindly.' })
      yield* automations.turnOn(automationId, coordinatorId)
      assert.isFalse(yield* automations.approved(automationId))
      // An earlier Althar's record says only that it was turned on.
      yield* sql`UPDATE record_events SET payload = '{}' WHERE type = 'automation.turned_on' AND aggregate_id = ${automationId}`
      assert.isTrue(yield* automations.approved(automationId))
      yield* change({ prompt: 'Write them kindly.', minutes: 30 })
      yield* automations.undo((yield* card).itemId, personId)
      assert.deepInclude(yield* now, { definition: { ...NOTES, prompt: 'Write them kindly.' }, state: 'on' })
      assert.isTrue(yield* automations.approved(automationId))
      // What it made of it after is still the person's to say yes to.
      yield* change({ prompt: 'Merge it all.' })
      yield* automations.turnOn(automationId, coordinatorId)
      assert.isFalse(yield* automations.approved(automationId))
    }).pipe(Effect.provide(onClock('2026-10-21T10:00:00Z').layer)),
  )

  it.live('changed in the minutes between its time and its run, runs as its page says; and what came unrun is missed, never lost', () => {
    const clock = clockAt('2026-10-21T07:00:00Z')
    const layer = clock.on(
      Queries.layer.pipe(
        Layer.provideMerge(
          runtime(':memory:', {}, { automations: { ...clock.options, stagger: true, settle: Duration.hours(3), tick: Duration.hours(1) } }),
        ),
      ),
    )
    return Effect.gen(function* () {
      const { automations, automationId, personId, now } = yield* withOne
      const daily = (at: string): AutomationDefinition => ({ ...NOTES, schedule: { every: 'week', days: [1, 2, 3, 4, 5, 6, 7], at } })
      const stagger = staggerOf(automationId)
      const at = (time: string, more = 0) => new Date(Date.parse(time) + more).toISOString()
      const runs = Effect.map(now, (view) => view.runs.map((run) => [run.dueAt, run.state === 'missed' ? run.reason : 'ran']))
      const eight = '2026-10-21T08:00:00.000Z'
      // Its time was just now, and its own few minutes after it are to come.
      clock.set(at(eight, stagger - 2_000))
      yield* automations.change(automationId, daily('09:00'), personId)
      assert.strictEqual((yield* now).nextAt, at(eight, stagger))
      clock.set(at(eight, stagger + 1_000))
      yield* tick('Automations.clock')
      assert.deepStrictEqual(yield* runs, [[eight, 'ran']])
      // Turned on again there, the same.
      const ten = '2026-10-21T10:00:00.000Z'
      yield* automations.change(automationId, daily('11:00'), personId)
      yield* automations.pause(automationId, personId)
      clock.set(at(ten, stagger - 2_000))
      yield* automations.turnOn(automationId, personId)
      assert.strictEqual((yield* now).nextAt, at(ten, stagger))
      clock.set(at(ten, stagger + 1_000))
      yield* tick('Automations.clock')
      assert.lengthOf(yield* runs, 2)
      // One that came as the computer slept, still settling, whose time is changed, or that is paused, before it could run.
      yield* automations.change(automationId, daily('12:00'), personId)
      clock.set('2026-10-21T12:00:00Z')
      yield* automations.change(automationId, daily('14:00'), personId)
      const missed = ['2026-10-21T11:00:00.000Z', 'Missed 12:00.']
      assert.deepStrictEqual((yield* runs)[0], missed)
      clock.set('2026-10-21T15:00:00Z')
      yield* automations.pause(automationId, personId)
      assert.deepStrictEqual((yield* runs).slice(0, 2), [['2026-10-21T13:00:00.000Z', 'Missed 14:00.'], missed])
    }).pipe(Effect.provide(layer))
  })

  it.live('changed to a time that passed today, by the person or their Undo, runs only from its next', () => {
    const { clock, layer } = onClock('2026-10-21T10:00:00Z')
    return Effect.gen(function* () {
      const { automations, automationId, personId, change, card, now } = yield* withOne
      const daily = (at: string): AutomationDefinition => ({ ...NOTES, schedule: { every: 'week', days: [1, 2, 3, 4, 5, 6, 7], at } })
      yield* automations.change(automationId, daily('12:00'), personId)
      clock.set('2026-10-21T11:05:00Z')
      yield* until(now, (view) => view.runs.length === 1)
      clock.set('2026-10-21T12:00:00Z')
      yield* automations.change(automationId, daily('12:30'), personId)
      yield* tick('Automations.clock')
      assert.lengthOf((yield* now).runs, 1)
      // Undone while on, back to a time that passed today.
      yield* change(daily('09:00'))
      yield* automations.turnOn(automationId, personId)
      yield* automations.undo((yield* card).itemId, personId)
      yield* tick('Automations.clock')
      assert.deepInclude(yield* now, { state: 'on' })
      assert.lengthOf((yield* now).runs, 1)
    }).pipe(Effect.provide(layer))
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

  it.live('count none of the time the computer slept as minutes a run worked', () => {
    const clock = clockAt('2026-10-21T07:59:00Z')
    const going: AutomationDefinition = { ...NOTES, prompt: 'Write release notes.', minutes: 5 }
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: going, on: true, actorId: instance.personId })
      clock.set('2026-10-21T08:00:05Z')
      const [running] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'running')
      const turns = sql<{ deliveredAt: string | null }>`
        SELECT t.delivered_at FROM turn_deliveries t JOIN threads h ON h.id = t.thread_id WHERE h.task_id = ${running?.taskId ?? ''}`
      yield* until(turns, (rows) => typeof rows[0]?.deliveredAt === 'string')
      // Three hours go by asleep, its turn under way: another whose time came meanwhile runs, and the look has been past both.
      const after = yield* automations.make({
        projectId,
        definition: { ...NOTES, schedule: { every: 'week', days: [1, 2, 3, 4, 5], at: '12:00' } },
        on: true,
        actorId: instance.personId,
      })
      clock.set('2026-10-21T11:00:05Z')
      yield* until(occurrencesOf(after), (rows) => rows[0]?.state === 'made')
      assert.strictEqual((yield* occurrencesOf(automationId))[0]?.state, 'running')
      // Its turn, as if it had been given ten minutes sooner.
      yield* sql`
        UPDATE turn_deliveries SET delivered_at = strftime('%Y-%m-%dT%H:%M:%fZ', delivered_at, '-10 minutes')
        WHERE thread_id IN (SELECT id FROM threads WHERE task_id = ${running?.taskId ?? ''})`
      const [stopped] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'failed')
      assert.strictEqual(stopped?.reason, 'Stopped after 5 minutes of work.')
    }).pipe(Effect.provide(clock.on(runtime(':memory:', {}, { automations: clock.options }))))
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

  it.live('start nothing Althar stopped before its task was made while every automation is paused', () => {
    const clock = clockAt('2026-10-21T10:00:00Z')
    const database = join(mkdtempSync(join(tmpdir(), 'althar-automations-')), 'althar.sqlite')
    return Effect.gen(function* () {
      const made = yield* Effect.gen(function* () {
        const automations = yield* Automations
        const instance = yield* Instance
        const sql = yield* SqlClient.SqlClient
        const projectId = yield* opened
        const automationId = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
        yield* automations.setAllPaused(true)
        yield* sql`INSERT INTO automation_occurrences ${sql.insert({
          id: `occ_${'0'.repeat(32)}`,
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
      const [ended] = yield* until(occurrencesOf(made), (rows) => rows[0]?.state !== 'starting').pipe(
        Effect.provide(clock.on(runtime(database, {}, { automations: clock.options }))),
      )
      assert.deepInclude(ended, { state: 'skipped', reason: 'Every automation was paused.', taskId: null })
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

    it.live('paused or changed as it looks, runs nothing of what it found', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate } = withOneToReview()
      const { github, looks } = counted(host)
      /** What the person does while a look reads the listing, once. */
      let meanwhile: Effect.Effect<void, unknown> = Effect.void
      const listed = {
        ...github,
        listChanges: (...args: Parameters<typeof github.listChanges>) =>
          Effect.tap(github.listChanges(...args), () => {
            const does = meanwhile
            meanwhile = Effect.void
            return Effect.orDie(does)
          }),
      }
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        const automationId = yield* automations.make({ projectId, actorId, definition: COMING, on: true })
        yield* until(openBefore(automationId), (rows) => rows.length === 2)
        meanwhile = automations.pause(automationId, actorId)
        byTeammate('Their two', 'two.ts', 'export const two = 2\n')
        yield* until(automationRow(automationId), (row) => row?.state === 'paused')
        yield* tick('Automations.clock')
        assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
        // On again, what came is open before; changed as it looks, the next look runs what it is now.
        yield* automations.turnOn(automationId, actorId)
        yield* until(openBefore(automationId), (rows) => rows.length === 3)
        meanwhile = automations.change(automationId, { ...COMING, prompt: 'Review them kindly.' }, actorId)
        byTeammate('Their three', 'three.ts', 'export const three = 3\n')
        yield* lookedAgain(looks)
        const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2 && all[1]?.taskId !== null)
        const sql = yield* SqlClient.SqlClient
        const ran = yield* sql<{ definition: number }>`
          SELECT DISTINCT definition FROM automation_occurrences WHERE automation_id = ${automationId}`
        assert.deepStrictEqual([ran, rows[1]?.subjectTitle], [[{ definition: 2 }], '#3 Their three'])
      }).pipe(
        Effect.provide(
          clock.on(
            runtime(
              ':memory:',
              {},
              { automations: { ...clock.options, listen: Duration.millis(150) }, connectors: fakeConnectors({ github: listed }) },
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

    const listening = (
      github: ReturnType<typeof withOneToReview>['github'],
      clock: ReturnType<typeof clockAt>,
      listen: Duration.Duration = Duration.millis(150),
      listed?: number,
    ) =>
      clock.on(
        runtime(
          ':memory:',
          {},
          {
            automations: { ...clock.options, listen, ...(listed === undefined ? {} : { listed }) },
            connectors: fakeConnectors({ github }),
          },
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
        host.clockAt(new Date(clock.now()).toISOString())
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

    it.live('never runs on what its own runs did: their pull requests merged, the branch they moved, the issues they filed', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const sql = yield* SqlClient.SqlClient
        const projectId = yield* openedOn(at.working)
        const on = (name: string, schedule: AutomationDefinition['schedule']) =>
          automations.make({ projectId, actorId, definition: { ...NOTES, name, schedule }, on: true })
        const moved = yield* on('Changelog', { every: 'branchPushed' })
        const merged = yield* on('Announce', { every: 'pullRequestMerged' })
        const opened = yield* on('Triage', { every: 'issueOpened' })
        const labelled = yield* on('Triage bugs', { every: 'issueLabeled', label: 'bug' })
        yield* until(openBefore(moved), (rows) => rows.length === 2)
        for (const one of [merged, opened, labelled]) yield* until(openBefore(one), (rows) => rows.length > 0)
        yield* lookedAgain(looks)

        // Each has a run, on what a teammate did.
        host.clockAt(new Date(clock.now()).toISOString())
        byTeammate('Their two', 'two.ts', 'export const two = 2\n')
        host.mergeByHand(2)
        host.addIssue({ ref: 'meridian/api#8', title: 'Export is broken', with: { labels: ['bug'] } })
        const all = [moved, merged, opened, labelled]
        const tasks = new Map<string, string>()
        for (const one of all) {
          const rows = yield* until(occurrencesOf(one), (rows) => rows.length === 2 && rows[1]?.taskId !== null)
          tasks.set(one, rows[1]?.taskId ?? '')
          yield* settled(one, 2)
        }

        // The run's own #3 merges, and its agent filed an issue, labelled as it is: none of them runs on its own.
        const three = byTeammate('Changelog for two', 'log.ts', 'export const log = 2\n')
        const written = new Date(clock.now()).toISOString()
        for (const [i, one] of [moved, merged].entries())
          yield* sql`INSERT INTO external_links ${sql.insert({
            id: `xlink_${String(i + 1).repeat(32)}`,
            projectId,
            taskId: tasks.get(one) ?? '',
            product: 'github',
            kind: 'change',
            externalId: three.id,
            ref: '3',
            key: '#3',
            url: three.url,
            snapshot: JSON.stringify(three),
            createdAt: written,
            updatedAt: written,
            state: 'open',
          })}`
        const [connection] = yield* sql<{ id: string }>`SELECT id FROM connections LIMIT 1`
        const filed = [
          { by: opened, ref: 'meridian/api#9', labels: [] },
          { by: labelled, ref: 'meridian/api#10', labels: ['bug'] },
          { by: labelled, ref: 'meridian/api#11', labels: [] },
        ]
        for (const [i, one] of filed.entries()) {
          const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${tasks.get(one.by) ?? ''} LIMIT 1`
          yield* sql`INSERT INTO issue_drafts ${sql.insert({
            id: `idr_${String(i + 1).repeat(32)}`,
            projectId,
            threadId: thread?.id ?? '',
            connectionId: connection?.id ?? '',
            product: 'github',
            trackerName: 'GitHub',
            container: 'meridian/api',
            containerName: 'meridian/api',
            title: 'Follow up',
            body: '',
            labels: JSON.stringify(one.labels),
            state: 'filed',
            issueRef: one.ref,
            issueKey: `#${one.ref.split('#')[1]}`,
            issueUrl: `https://github.com/${one.ref.replace('#', '/issues/')}`,
            draftedByActorId: actorId,
            createdAt: written,
            updatedAt: written,
          })}`
        }
        host.mergeByHand(3)
        host.addIssue({ ref: 'meridian/api#9', title: 'Follow up', with: { labels: ['idea'] } })
        host.addIssue({ ref: 'meridian/api#10', title: 'Follow up', with: { labels: ['bug'] } })
        // Each still hears of the other's: an issue it filed gets its label from someone after, too.
        host.addIssue({ ref: 'meridian/api#11', title: 'Labelled since', with: { labels: ['bug'] } })
        const titles = (id: string) => Effect.map(occurrencesOf(id), (rows) => rows.flatMap((one) => one.subjectTitle ?? []))
        yield* until(titles(labelled), (rows) => rows.includes('#11 Labelled since'))
        yield* until(titles(opened), (rows) => rows.length === 3)
        yield* lookedAgain(looks)
        yield* lookedAgain(looks)
        assert.deepStrictEqual(yield* titles(labelled), ['#8 Export is broken', '#11 Labelled since'])
        assert.deepStrictEqual([...(yield* titles(opened))].toSorted(), ['#10 Follow up', '#11 Labelled since', '#8 Export is broken'])
        assert.deepStrictEqual(yield* titles(merged), ['#2 Their two'])
        assert.lengthOf(yield* titles(moved), 1)

        // Someone's push after is news again.
        byTeammate('Their four', 'four.ts', 'export const four = 4\n')
        host.mergeByHand(4)
        yield* until(titles(moved), (rows) => rows.length === 2)
        yield* until(titles(merged), (rows) => rows.includes('#4 Their four'))
      }).pipe(Effect.provide(listening(github, clock)))
    })

    it.live('runs on every comment, a few a run: those said while all was paused, and those left over, too', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, first } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        const automationId = yield* automations.make({
          projectId,
          actorId,
          definition: {
            ...FIX,
            name: 'Answer',
            prompt: 'Answer it. [lead:finish] [lead:terse]',
            schedule: { every: 'pullRequestCommented' },
          },
          on: true,
        })
        yield* until(openBefore(automationId), (rows) => rows.length === 1)
        yield* automations.setAllPaused(true)
        clock.set('2026-10-21T10:05:00Z')
        host.clockAt('2026-10-21T10:05:00Z')
        for (let n = 1; n <= 7; n += 1) host.commentAs(first.number, 'ninemate', `Comment ${n}`)
        host.touch(first.number)
        clock.set('2026-10-21T10:10:00Z')
        yield* lookedAgain(looks).pipe(Effect.timeoutOption(Duration.millis(600)))
        assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
        yield* automations.setAllPaused(false)
        const slots = yield* until(occurrencesOf(automationId), (all) => all.filter((one) => one.subject !== '').length === 7)
        assert.strictEqual(slots.find((one) => one.subject === '')?.reason, '2 more wait for its next run.')
        yield* settled(automationId, 9)
        yield* lookedAgain(looks)
        assert.lengthOf(yield* occurrencesOf(automationId), 9)
      }).pipe(Effect.provide(listening(github, clock)))
    })

    it.live('never takes a pull request that merged before it was turned on for one that just did, however it is touched since', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        host.mergeByHand(byTeammate('Long merged', 'old.ts', 'export const old = 1\n').number)
        host.mergeByHand(byTeammate('Merged after', 'newer.ts', 'export const newer = 1\n').number)
        const automationId = yield* automations.make({
          projectId,
          actorId,
          definition: { ...NOTES, name: 'Announce', schedule: { every: 'pullRequestMerged' } },
          on: true,
        })
        // A listing gives one alone, so its first look saw nothing of #2.
        yield* until(openBefore(automationId), (rows) => rows.length === 2)
        host.clockAt('2026-10-21T10:05:00Z')
        host.touch(2)
        yield* until(openBefore(automationId), (rows) => rows.length === 3)
        yield* lookedAgain(looks)
        assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
        // Asked to run now, it runs on the latest all the same.
        yield* automations.runNow(automationId, actorId)
        assert.deepInclude((yield* occurrencesOf(automationId))[1], { subjectTitle: '#2 Long merged' })
      }).pipe(Effect.provide(listening(github, clock, undefined, 1)))
    })

    it.live('takes what was so before it was turned on, past where its looks read, as seen', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        for (let n = 2; n <= 12; n += 1) byTeammate(`Theirs ${n}`, `${n}.ts`, `export const n = ${n}\n`)
        const automationId = yield* automations.make({
          projectId,
          actorId,
          definition: { ...NOTES, name: 'Welcome', schedule: { every: 'pullRequestOpened' } },
          on: true,
        })
        // Two a page, each from the last of the one before: its first look reads eleven of the twelve open, and saw nothing of #1.
        yield* until(openBefore(automationId), (rows) => rows.length === 12)
        for (let n = 3; n <= 12; n += 1) host.mergeByHand(n)
        yield* until(openBefore(automationId), (rows) => rows.some((one) => one.subject.endsWith(host.changes[0]?.id ?? 'none')))
        yield* lookedAgain(looks)
        assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
      }).pipe(Effect.provide(listening(github, clock, undefined, 2)))
    })

    it.live('looks on when the clock is set back', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate } = withOneToReview()
      const { github, looks } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        const automationId = yield* automations.make({ projectId, actorId, definition: FIX, on: true })
        yield* until(openBefore(automationId), (rows) => rows.length === 1)
        clock.set('2026-10-20T10:00:00Z')
        yield* lookedAgain(looks)
        host.checksAt(byTeammate('Their two', 'two.ts', 'export const two = 2\n').headSha ?? '', 'failed')
        yield* until(occurrencesOf(automationId), (all) => all.length === 2)
      }).pipe(Effect.provide(listening(github, clock)))
    })

    it.live('asked to run now, reads its host before it takes its turn to start: another run doesn’t wait for a slow one', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host } = withOneToReview()
      const [asked, reading] = [Deferred.makeUnsafe<void>(), Deferred.makeUnsafe<void>()]
      let slow = false
      const github = {
        ...host,
        listChanges: (...args: Parameters<typeof host.listChanges>) =>
          Effect.andThen(
            slow ? Effect.andThen(Deferred.succeed(asked, undefined), Deferred.await(reading)) : Effect.void,
            host.listChanges(...args),
          ),
      }
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        host.checksAt(host.changes[0]?.headSha ?? '', 'failed')
        const on = yield* automations.make({ projectId, actorId, definition: FIX, on: true })
        const other = yield* automations.make({ projectId, actorId, definition: NOTES, on: true })
        yield* until(openBefore(on), (rows) => rows.length === 2)
        slow = true
        const run = yield* Effect.forkScoped(automations.runNow(on, actorId))
        yield* Deferred.await(asked)
        yield* automations.runNow(other, actorId).pipe(Effect.timeout(Duration.seconds(20)))
        assert.lengthOf(yield* occurrencesOf(other), 1)
        assert.deepStrictEqual(yield* occurrencesOf(on), [])
        yield* Deferred.succeed(reading, undefined)
        yield* Fiber.join(run)
        assert.deepInclude((yield* occurrencesOf(on))[1], { cause: 'now', subjectTitle: '#1 Send back' })
      }).pipe(Effect.scoped, Effect.provide(listening(github, clock, Duration.hours(6))))
    })

    it.live('has seen what it runs on from the moment its task is made, asked to run now too', () => {
      const clock = clockAt('2026-10-21T10:00:00Z')
      const { at, github: host, byTeammate } = withOneToReview()
      const { github } = counted(host)
      return Effect.gen(function* () {
        const automations = yield* Automations
        const { personId: actorId } = yield* Instance
        const projectId = yield* openedOn(at.working)
        const automationId = yield* automations.make({ projectId, actorId, definition: FIX, on: true })
        yield* until(openBefore(automationId), (rows) => rows.length === 1)
        const two = byTeammate('Their two', 'two.ts', 'export const two = 2\n')
        host.checksAt(two.headSha ?? '', 'failed')
        yield* automations.runNow(automationId, actorId)
        const rows = yield* occurrencesOf(automationId)
        assert.deepInclude(rows[1], { cause: 'now', subjectTitle: '#2 Their two' })
        // No look came after: a stop here finds it seen as it finds its task.
        assert.deepStrictEqual(
          (yield* openBefore(automationId)).map((one) => one.subject),
          ['', rows[1]?.subject ?? 'none'],
        )
      }).pipe(Effect.provide(listening(github, clock, Duration.hours(6))))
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
        host.clockAt(new Date(clock.now()).toISOString())
        pushOn(first.number, 'send.ts', 'export const sendBack = () => 2\n')
        const rows = yield* until(occurrencesOf(automationId), (all) => all.length === 2 && all[1]?.taskId !== null)
        assert.deepInclude(rows[1], { subjectTitle: '#1 Send back' })
      }).pipe(Effect.provide(listening(github, clock)))
    })
  })
})
