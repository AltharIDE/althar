import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { AutomationCard, AutomationDefinition } from '@althar/contracts'
import { makeFakeService } from '@althar/connectors/testing'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { AutomationRefused, Automations } from '../src/Automations'
import type { AutomationOptions } from '../src/Config'
import { Connections } from '../src/Connections'
import { Coordinator } from '../src/Coordinator'
import { Instance } from '../src/Instance'
import { Policies } from '../src/Policies'
import { Projects } from '../src/Projects'
import { timestamp } from '../src/records'
import { Runs } from '../src/Runs'
import * as Runtime from '../src/Runtime'
import { fakeConnectors, HOST, hosted, repository, runtime, until } from './support'

/*
 * Automations at their edges (docs/plans/automations.md): what the person
 * and the coordinator are told where an automation, a project or a card
 * isn't there; turning on, pausing and posting reviews, asked twice, change
 * it once; Undo putting back where it stood, paused or proposed; a
 * definition the store can't read, which nothing runs and every screen
 * leaves out; the limits a run meets, of open pull requests and of runs a
 * day; a review run with nowhere to look, or a host that refuses its
 * listing; and how a run under way ends, by its task, its review, or its
 * lead, and how its failures in a row are counted. The clock is the test's,
 * on a Wednesday at noon in London, after the day's 9:00 has come.
 */

const LONDON = 'Europe/London'

/** A clock fixed at noon, put forward from real time as it passes, so what the runtime waits for still comes. */
const clocked = <A, E, R>(layer: Layer.Layer<A, E, R>) => {
  const ahead = Date.parse('2026-10-21T11:00:00Z') - Date.now()
  const now = () => Date.now() + ahead
  const clock = Layer.effect(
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
  return layer.pipe(Layer.provideMerge(clock))
}

const options: AutomationOptions = { zone: () => LONDON, tick: Duration.millis(100), settle: Duration.zero, stagger: false }

const onClock = (database = ':memory:', more: Parameters<typeof runtime>[2] = {}) =>
  clocked(runtime(database, {}, { automations: options, ...more }))

/** Release notes every weekday at 9:00. */
const NOTES: AutomationDefinition = {
  name: 'Release notes',
  prompt: 'Write release notes from what merged this week.',
  schedule: { every: 'week', days: [1, 2, 3, 4, 5], at: '09:00' },
  zone: LONDON,
  lead: { agentId: 'codex', model: null },
  work: { kind: 'task', review: null, end: null },
  allowEverything: true,
  minutes: 45,
  late: 'once',
}

const REVIEW: AutomationDefinition = {
  ...NOTES,
  name: 'Morning review',
  prompt: 'Review the new pull requests.',
  lead: { agentId: 'claude-code', model: null },
  work: { kind: 'review' },
}

const opened = Effect.gen(function* () {
  const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  return project.projectId as ProjectId
})

const rowOf = (automationId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ state: string; pausedBy: string | null; pauseReason: string | null; postsReviews: number }>`
      SELECT state, paused_by, pause_reason, posts_reviews FROM automations WHERE id = ${automationId}`
    return row
  })

const cardsOf = (automationId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ id: string; content: string }>`
      SELECT id, content FROM thread_items WHERE kind = 'automation' AND json_extract(content, '$.automationId') = ${automationId}
      ORDER BY sequence`
    return rows.map((row) => ({ id: row.id, card: JSON.parse(row.content) as AutomationCard }))
  })

const occurrencesOf = (automationId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ id: string; slot: string; state: string; reason: string | null }>`
      SELECT id, slot, state, reason FROM automation_occurrences WHERE automation_id = ${automationId} ORDER BY fired_at, rowid`
  })

/** An occurrence as the store keeps one, put there as an earlier run left it. */
const occurrence = (
  projectId: ProjectId,
  automationId: string,
  row: {
    readonly slot: string
    readonly state: string
    readonly firedAt: string
    readonly reason?: string | null
    readonly subject?: string
    readonly taskId?: string | null
  },
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const id = yield* newId(Ids.automationOccurrence)
    const ended = ['made', 'nothing', 'failed', 'missed', 'skipped'].includes(row.state)
    yield* sql`INSERT INTO automation_occurrences ${sql.insert({
      id,
      projectId,
      automationId,
      definition: 1,
      cause: 'schedule',
      slot: row.slot,
      subject: row.subject ?? '',
      state: row.state,
      reason: row.reason ?? null,
      taskId: row.taskId ?? null,
      dueAt: row.firedAt,
      firedAt: row.firedAt,
      endedAt: ended ? row.firedAt : null,
    })}`
    return id
  })

/** A task of the project as a run's would be, set where the test says, without its lead started. */
const runTask = (projectId: ProjectId, state: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const task = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title: `A run, ${state}`,
      draft: true,
    })
    yield* sql`UPDATE tasks SET state = ${state} WHERE id = ${task.taskId}`
    return task
  })

describe('automations asked about what isn’t there', () => {
  it.live('make none in a project Althar doesn’t have, and find none by a name nothing has', () =>
    Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* opened
      const missing = yield* Effect.flip(automations.make({ projectId: 'prj_nowhere', definition: NOTES, actorId: instance.personId }))
      assert.strictEqual((missing as { _tag?: string })._tag, 'NotFound')
      const automationId = yield* automations.make({ projectId, definition: NOTES, actorId: instance.personId })
      assert.strictEqual((yield* automations.find(projectId, '  release NOTES ')).id, automationId)
      assert.strictEqual((yield* automations.find(projectId, automationId)).name, 'Release notes')
      const none = yield* Effect.flip(automations.find(projectId, 'Nightly'))
      assert.instanceOf(none, AutomationRefused)
      assert.strictEqual((none as AutomationRefused).message, 'The project has no automation called Nightly. list_automations lists them.')
      // Deleted, it isn't there to read, and Undo of a card that isn't there says so.
      yield* automations.remove(automationId, instance.personId)
      assert.strictEqual(((yield* Effect.flip(automations.read(automationId))) as { _tag?: string })._tag, 'NotFound')
      assert.strictEqual(((yield* Effect.flip(automations.undo('item_nowhere', instance.personId))) as { _tag?: string })._tag, 'NotFound')
    }).pipe(Effect.provide(onClock())),
  )
})

describe('an automation asked twice', () => {
  it.live('is turned on, paused and set to post its reviews once, and a card with nothing asked stays as it is', () =>
    Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const automationId = yield* automations.propose({ projectId, threadId, definition: NOTES, actorId: instance.personId })
      const [proposed] = yield* cardsOf(automationId)
      assert.isNull(proposed?.card.ask)
      // Turned on from its card, which asked nothing; then again, and from a card that isn't there.
      yield* automations.turnOn(automationId, instance.personId, proposed?.id)
      yield* automations.turnOn(automationId, instance.personId)
      yield* automations.turnOn(automationId, instance.personId, 'item_nowhere')
      assert.strictEqual((yield* rowOf(automationId))?.state, 'on')
      const [on] = yield* cardsOf(automationId)
      assert.strictEqual(on?.card.state, 'on')
      assert.isNull(on?.card.ask)
      assert.strictEqual(on?.card.nextAt, '2026-10-22T08:00:00.000Z')
      // Paused by the person, twice: it stays paused by them.
      yield* automations.pause(automationId, instance.personId)
      yield* automations.pause(automationId, instance.personId)
      assert.deepInclude(yield* rowOf(automationId), { state: 'paused', pausedBy: 'person', pauseReason: null })
      // Its reviews post themselves, asked twice: once.
      yield* automations.setPostsReviews(automationId, true, instance.personId)
      yield* automations.setPostsReviews(automationId, true, instance.personId)
      assert.isTrue((yield* automations.read(automationId)).postsReviews)
      const sql = yield* SqlClient.SqlClient
      const facts = yield* sql<{ type: string }>`
        SELECT type FROM record_events WHERE aggregate_type = 'automation' AND aggregate_id = ${automationId} ORDER BY sequence`
      assert.deepStrictEqual(
        facts.map((one) => one.type),
        ['automation.made', 'automation.turned_on', 'automation.paused', 'automation.paused', 'automation.posts_reviews_set'],
      )
    }).pipe(Effect.provide(onClock())),
  )

  it.live('Undo puts back where it stood: paused where the person paused it, proposed where it was never on', () =>
    Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      // A card that changed nothing has nothing to undo.
      const proposed = yield* automations.propose({ projectId, threadId, definition: NOTES, actorId: instance.personId })
      const [first] = yield* cardsOf(proposed)
      yield* automations.undo(first?.id ?? '', instance.personId)
      assert.strictEqual((yield* rowOf(proposed))?.state, 'proposed')
      // Changed while proposed: it needs no turning on again, and Undo leaves it proposed with what it was.
      const wider = { ...NOTES, minutes: 90 }
      assert.deepStrictEqual(
        yield* automations.changeFor({ automationId: proposed, threadId, definition: wider, actorId: instance.personId }),
        { again: false },
      )
      const [, changed] = yield* cardsOf(proposed)
      yield* automations.undo(changed?.id ?? '', instance.personId)
      assert.strictEqual((yield* automations.read(proposed)).definition.minutes, 45)
      assert.strictEqual((yield* rowOf(proposed))?.state, 'proposed')

      // On, then paused by the person; the coordinator widens it, which makes it proposed; Undo puts it back paused.
      const paused = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
      yield* automations.pause(paused, instance.personId)
      assert.deepStrictEqual(
        yield* automations.changeFor({ automationId: paused, threadId, definition: wider, actorId: instance.personId }),
        { again: true },
      )
      assert.strictEqual((yield* rowOf(paused))?.state, 'proposed')
      const [widened] = yield* cardsOf(paused)
      yield* automations.undo(widened?.id ?? '', instance.personId)
      assert.deepInclude(yield* rowOf(paused), { state: 'paused', pausedBy: 'person' })
      assert.strictEqual((yield* automations.read(paused)).definition.minutes, 45)
    }).pipe(Effect.provide(onClock())),
  )
})

describe('an automation whose definition can’t be read', () => {
  it.live('runs nothing, is left out of its project’s list, refuses to be read or asked about, and its card has no next time', () =>
    Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const automationId = yield* automations.propose({ projectId, threadId, definition: NOTES, actorId: instance.personId })
      yield* automations.turnOn(automationId, instance.personId)
      const readable = yield* automations.make({ projectId, definition: NOTES, actorId: instance.personId })
      yield* sql`UPDATE automation_definitions SET parts = '{}' WHERE automation_id = ${automationId}`
      const said = "“Release notes” can't be read; make it again."
      for (const asked of [
        automations.read(automationId),
        automations.runNow(automationId, instance.personId),
        automations.ask({ automationId, threadId, what: 'run' }),
        automations.changeFor({ automationId, threadId, definition: NOTES, actorId: instance.personId }),
      ]) {
        const refused = yield* Effect.flip(asked)
        assert.instanceOf(refused, AutomationRefused)
        assert.strictEqual((refused as AutomationRefused).message, said)
      }
      assert.deepStrictEqual(
        (yield* automations.list(projectId)).map((one) => one.id),
        [readable],
      )
      // Every automation paused, its card is rewritten as it stands, with no time it would run.
      yield* automations.setAllPaused(true)
      const [card] = yield* cardsOf(automationId)
      assert.strictEqual(card?.card.state, 'on')
      assert.isNull(card?.card.nextAt)
      // The clock looks past it: nothing of it runs.
      yield* Effect.sleep('300 millis')
      assert.deepStrictEqual(yield* occurrencesOf(automationId), [])
    }).pipe(Effect.provide(onClock())),
  )
})

describe('an automation’s run at its limits', () => {
  it.live('is refused while five of its pull requests are open, and once automations have run 24 times today', () =>
    Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      const drafting = yield* automations.make({
        projectId,
        definition: { ...NOTES, name: 'Dependency bumps', work: { kind: 'task', review: null, end: 'draft' } },
        on: true,
        actorId: instance.personId,
      })
      const at = yield* timestamp
      for (let one = 1; one <= 5; one += 1) {
        const task = yield* runTask(projectId, 'open')
        yield* occurrence(projectId, drafting, { slot: `now:${one}`, state: 'made', firedAt: at, taskId: task.taskId })
        yield* sql`INSERT INTO external_links ${sql.insert({ id: yield* newId(Ids.externalLink), projectId, taskId: task.taskId, product: 'github', kind: 'change', externalId: `pr-${one}`, ref: String(one), key: String(one), url: `${HOST}/meridian/api/pull/${one}`, snapshot: JSON.stringify({ state: 'open' }), listening: 1, createdAt: at, updatedAt: at })}`
      }
      const open = yield* Effect.flip(automations.runNow(drafting, instance.personId))
      assert.strictEqual((open as AutomationRefused).message, '5 of its pull requests were open.')

      // Runs today across every automation: 24 of them, a skip and a miss not counted, and no automation runs again today.
      const notes = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
      for (let one = 6; one <= 24; one += 1) yield* occurrence(projectId, drafting, { slot: `now:${one}`, state: 'nothing', firedAt: at })
      yield* occurrence(projectId, drafting, { slot: 'now:skipped', state: 'skipped', firedAt: at })
      yield* occurrence(projectId, drafting, { slot: 'now:missed', state: 'missed', firedAt: at })
      const many = yield* Effect.flip(automations.runNow(notes, instance.personId))
      assert.strictEqual((many as AutomationRefused).message, 'Automations had run 24 times today.')
      assert.deepStrictEqual(yield* occurrencesOf(notes), [])
    }).pipe(Effect.provide(onClock())),
  )
})

describe('a review automation’s run with nothing to read', () => {
  it.live('fails where none of the project’s repositories is on a host that reviews', () =>
    Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const projectId = yield* opened
      const automationId = yield* automations.make({ projectId, definition: REVIEW, on: true, actorId: instance.personId })
      yield* automations.runNow(automationId, instance.personId)
      const [ran] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'failed')
      assert.strictEqual(ran?.reason, 'None of the project’s repositories is on a host connected for pull request reviews.')
    }).pipe(Effect.provide(onClock())),
  )

  it.live('fails saying why where its host refused to list the pull requests', () => {
    const { working } = hosted()
    const host = makeFakeService()
    host.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const automationId = yield* automations.make({
        projectId: project.projectId,
        definition: { ...REVIEW, work: { kind: 'review', reviewRequested: true } },
        on: true,
        actorId: instance.personId,
      })
      // Its summary says it reviews only what asks for the account's review.
      assert.isTrue((yield* automations.list(project.projectId))[0]?.reviewRequested)
      host.failNext('listChanges', 'forbidden', undefined, 403, { message: 'Resource not accessible by integration' })
      yield* automations.runNow(automationId, instance.personId)
      const [ran] = yield* until(occurrencesOf(automationId), (rows) => rows[0]?.state === 'failed')
      assert.strictEqual(ran?.reason, 'The host refused to list its pull requests: Resource not accessible by integration')
    }).pipe(Effect.provide(onClock(':memory:', { connectors: fakeConnectors({ github: host }) })))
  })
})

describe('a run under way', () => {
  it.live('ends by its task: abandoned, failed or stopped; and a review’s by its lead going before it drafted one', () =>
    Effect.gen(function* () {
      const automations = yield* Automations
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const projectId = yield* opened
      // Proposed, so nothing of its own runs meanwhile; its runs under way are still watched.
      const automationId = yield* automations.make({ projectId, definition: NOTES, actorId: instance.personId })
      const at = yield* timestamp
      const workflowVersionId = yield* (yield* Runs).workflowVersion
      const policy = yield* (yield* Policies).current(projectId)
      const withRun = (taskId: string, state: string, n: number) =>
        sql`INSERT INTO runs (id, task_id, project_id, workflow_version_id, policy_id, state, created_at)
          VALUES (${`run_${String(n).padStart(32, '0')}`}, ${taskId}, ${projectId}, ${workflowVersionId}, ${policy.id}, ${state}, ${at})`
      const abandoned = yield* runTask(projectId, 'abandoned')
      const failed = yield* runTask(projectId, 'open')
      yield* withRun(failed.taskId, 'failed', 1)
      const cancelled = yield* runTask(projectId, 'open')
      yield* withRun(cancelled.taskId, 'cancelled', 2)
      // Two reviews: one settled with no draft, one whose lead's session failed.
      const reviewLink = (taskId: string, n: number) =>
        Effect.gen(function* () {
          yield* sql`INSERT INTO external_links ${sql.insert({ id: yield* newId(Ids.externalLink), projectId, taskId, product: 'github', kind: 'review', externalId: `pr-${n}`, ref: String(n), key: String(n), url: `${HOST}/meridian/api/pull/${n}`, snapshot: '{}', listening: 1, createdAt: at, updatedAt: at })}`
        })
      const settled = yield* runTask(projectId, 'done')
      yield* reviewLink(settled.taskId, 1)
      const lost = yield* runTask(projectId, 'open')
      yield* reviewLink(lost.taskId, 2)
      yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: yield* newId(Ids.providerSession), projectId, threadId: lost.threadId, agentId: 'claude-code', state: 'failed', startedAt: at })}`
      const slots = [
        [abandoned, 'Its task was abandoned.'],
        [failed, 'Its task failed.'],
        [cancelled, 'Its task was stopped.'],
        [settled, 'Its lead drafted no review.'],
        [lost, 'Its lead stopped before it drafted a review.'],
      ] as const
      for (const [index, [task]] of slots.entries())
        yield* occurrence(projectId, automationId, { slot: `now:${index}`, state: 'running', firedAt: at, taskId: task.taskId })
      const ended = yield* until(occurrencesOf(automationId), (rows) => rows.every((row) => row.state !== 'running'))
      assert.deepStrictEqual(
        ended.map((row) => [row.state, row.reason]),
        slots.map(([, reason], index) => [index === 3 ? 'nothing' : 'failed', reason]),
      )
      // Proposed, it isn't paused by its failures: only one that is on is.
      assert.strictEqual((yield* rowOf(automationId))?.state, 'proposed')
    }).pipe(Effect.provide(onClock())),
  )

  it.live('counts failures in a row by slot, past skips, and pauses itself after three', () =>
    Effect.gen(function* () {
      const database = join(mkdtempSync(join(tmpdir(), 'althar-automation-failures-')), 'profile.sqlite')
      const made = yield* Effect.gen(function* () {
        const automations = yield* Automations
        const instance = yield* Instance
        const projectId = yield* opened
        const automationId = yield* automations.make({ projectId, definition: NOTES, on: true, actorId: instance.personId })
        const at = (minute: number) => `2026-10-21T10:${String(minute).padStart(2, '0')}:00.000Z`
        // Oldest first: a slot that made something, and one that found nothing beside a failed review; those don't break a
        // streak that came after them.
        yield* occurrence(projectId, automationId, { slot: 's1', state: 'made', firedAt: at(1) })
        yield* occurrence(projectId, automationId, { slot: 's1', state: 'failed', firedAt: at(2), subject: 'pr:1' })
        yield* occurrence(projectId, automationId, { slot: 's1', state: 'made', firedAt: at(3), subject: 'pr:2' })
        yield* occurrence(projectId, automationId, { slot: 's2', state: 'nothing', firedAt: at(4) })
        yield* occurrence(projectId, automationId, { slot: 's2', state: 'failed', firedAt: at(5), subject: 'pr:3' })
        yield* occurrence(projectId, automationId, { slot: 's2', state: 'nothing', firedAt: at(6), subject: 'pr:4' })
        // Then a review Althar stopped before it started, which fails when it is back; a skip; and two failures, the last
        // saying nothing of why.
        yield* occurrence(projectId, automationId, { slot: 's3', state: 'starting', firedAt: at(7), subject: 'pr:5' })
        yield* occurrence(projectId, automationId, {
          slot: 's4',
          state: 'skipped',
          firedAt: at(8),
          reason: 'Its last run was still going.',
        })
        yield* occurrence(projectId, automationId, { slot: 's5', state: 'failed', firedAt: at(9), reason: 'Its task failed.' })
        yield* occurrence(projectId, automationId, { slot: 's6', state: 'failed', firedAt: at(10) })
        return automationId
      }).pipe(Effect.provide(onClock(database)))
      // Althar starts again: the review left starting fails, and with it the third failure in a row pauses the automation.
      yield* Effect.gen(function* () {
        const row = yield* until(rowOf(made), (one) => one?.state === 'paused')
        assert.deepInclude(row, { pausedBy: 'itself', pauseReason: 'Its last 3 runs failed.' })
        const [left] = (yield* occurrencesOf(made)).filter((one) => one.slot === 's3')
        assert.deepInclude(left, { state: 'failed', reason: 'Althar stopped before its task started.' })
      }).pipe(Effect.provide(onClock(database)))
    }),
  )
})
