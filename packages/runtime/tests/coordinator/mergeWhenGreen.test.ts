import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { CheckState } from '@althar/connectors'
import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { Ids, newId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Fiber, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { snapshotColumns } from '../../src/store/records/linkSnapshots'
import { Changes } from '../../src/workflow/changes/changes'
import { Connections } from '../../src/connections/connections'
import { Instance } from '../../src/store/instance/instance'
import { CALLED_OFF, pressSubject } from '../../src/connections/errands/errands'
import { MergeLine, sentBack } from '../../src/coordinator/mergeLine'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import { timestamp } from '../../src/store/records/records'
import * as Runtime from '../../src/runtime'

import { fakeConnectors, HOST, hosted, runtime, until } from '../support/support'

/*
 * Merge when checks pass, pressed on a task's card: the press keeps a merge
 * errand of the line's in the task's thread, which the line takes step by
 * step itself, with no agent's turn, through the host's queue or auto-merge
 * where it has one, and Althar's own line elsewhere. What would step it out
 * of line sends it back, saying why; Don't merge calls it off. The line is
 * swept here by hand.
 */

const host = (
  options: {
    readonly autoMerge?: boolean
    readonly rulesWait?: (number: number) => boolean
    readonly hosting?: { readonly autoMergesAtHead: boolean }
    readonly product?: 'github' | 'bitbucket_dc'
    readonly waitsFor?: (method: string) => Effect.Effect<void>
    readonly conflictsOf?: (number: number) => boolean
  } = {},
) => {
  const checks = new Map<string, CheckState>()
  const service = makeFakeService({
    ...options,
    checksFor: (_number, sha) => [{ name: 'test', state: checks.get(sha) ?? 'passed' }],
    checksOn: (sha) => [{ name: 'post-merge', state: checks.get(sha) ?? 'passed' }],
  })
  service.addRepository(['meridian', 'api'])
  const number = service.addPullRequest({ path: ['meridian', 'api'], title: 'Retry refunds', author: 'you' }).number
  return { service, checks, number }
}

const layer = (service: FakeService, database = ':memory:') =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        database,
        {},
        { connectors: fakeConnectors({ github: service }), signedOut: ['claude-code'], mergeLineEvery: Duration.infinity },
      ),
    ),
  )

/** The project, and a task following the pull request given, with its link through the connection. */
const taskOf = (path: string, number: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path })
    const task = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', { title: 'Retry refunds' }),
      projectId: project.projectId,
      title: 'Retry refunds',
    })
    const url = `${HOST}/meridian/api/pull/${number}`
    const linkId = yield* newId(Ids.externalLink)
    const at = yield* timestamp
    const [connection] = yield* sql<{ id: string }>`SELECT id FROM connections WHERE product = 'github' LIMIT 1`
    yield* sql`INSERT INTO external_links ${sql.insert({ id: linkId, projectId: project.projectId, taskId: task.taskId, connectionId: connection?.id ?? null, product: 'github', kind: 'change', externalId: String(number), ref: String(number), key: String(number), url, ...snapshotColumns({ number, title: 'Retry refunds', url, state: 'open', draft: false, headSha: `head-${number}`, additions: null, deletions: null, changedFiles: null, checks: null, target: 'main', words: { noun: 'pull request', short: 'PR', prefix: '#' }, repository: ['meridian', 'api'] }), listening: 1, createdAt: at, updatedAt: at })}`
    return { projectId: project.projectId, taskId: task.taskId, threadId: task.threadId, url, linkId }
  })

type Task = Effect.Success<ReturnType<typeof taskOf>>

/** A press, as the window sends it: answered at once, its errand kept behind it, which this waits for, or its answer. */
const press = (task: Task, head: string, pressId = 'cmd_1') =>
  Effect.gen(function* () {
    yield* Effect.flatMap(MergeLine, (line) => line.press({ projectId: task.projectId, taskId: task.taskId, url: task.url, head, pressId }))
    yield* until(shown(task), (now) => now?.press === pressId && (now.state === 'sent_back' || now.head !== undefined))
  })
const leave = (task: Task, pressId = 'leave_1') =>
  Effect.flatMap(MergeLine, (line) => line.unpress({ projectId: task.projectId, taskId: task.taskId, url: task.url, pressId }))

/** The pull request as its host has it now: whether it is still in its queue, or set to auto-merge. */
const onHost = (service: FakeService, number: number) =>
  Effect.gen(function* () {
    const repository = yield* service.repository(['meridian', 'api'])
    const change = yield* service.change(repository, number, { queue: true })
    return { queued: change.queued === true, autoMerge: change.autoMerge === true }
  })
const sweep = (task: Task) => Effect.flatMap(MergeLine, (line) => line.tick(task.projectId))

/** The press's errand: its state, and why, where it was called off. */
const errandOf = (task: Task) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ state: string; reason: string | null; messageId: string }>`
      SELECT e.state, e.reason, e.message_id FROM errands e JOIN errand_steps s ON s.errand_id = e.id
      WHERE s.task_id = ${task.taskId} ORDER BY e.created_at DESC, e.rowid DESC LIMIT 1`
    return row
  })

/** Whether anything woke an agent: news in any thread. */
const newsSent = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  return (yield* sql<{ body: string }>`SELECT body FROM user_inputs WHERE input_origin = 'news'`).map((row) => row.body)
})

/** Where its Change card says it stands, but for which errand it waits in, whose id is made anew. */
const shown = (task: Task) =>
  Effect.gen(function* () {
    const read = yield* Effect.orDie((yield* Queries).thread(task.threadId))
    const said = read.task?.changes.find((one) => one.url === task.url)?.whenGreen
    if (said === undefined) return undefined
    const { errand, ...rest } = said
    if (errand !== undefined) assert.strictEqual(rest.state, 'waiting')
    return rest
  })

describe('Merge when checks pass', () => {
  it.live('waits while its checks run, then merges by itself, with no agent woken', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      assert.isTrue((yield* errandOf(task))?.messageId.startsWith('press:'))
      assert.deepStrictEqual(yield* shown(task), { state: 'waiting', head: `head-${number}`, press: 'cmd_1' })

      yield* sweep(task)
      assert.deepStrictEqual(service.merged, [])
      // Pressed again, as a press sent twice: the one errand goes on, the first press's.
      yield* Effect.flatMap(MergeLine, (line) =>
        line.press({ projectId: task.projectId, taskId: task.taskId, url: task.url, head: `head-${number}`, pressId: 'cmd_2' }),
      )
      yield* sweep(task)
      // Said to the latest press, which joined the errand the first kept.
      assert.strictEqual((yield* shown(task))?.press, 'cmd_2')

      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(
        service.merged.map((one) => [one.number, one.how, one.head]),
        [[number, 'merge', `head-${number}`]],
      )
      assert.strictEqual((yield* errandOf(task))?.state, 'done')
      assert.deepStrictEqual(yield* newsSent, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a failed check sends it back, saying why, and a press again puts it back', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'failed')
      yield* sweep(task)
      assert.deepStrictEqual(yield* errandOf(task), { state: 'cancelled', reason: sentBack.failed, messageId: 'press:cmd_1' })
      assert.deepStrictEqual(yield* shown(task), { state: 'sent_back', reason: sentBack.failed, press: 'cmd_1' })
      // Green again, nothing merges it: it was sent back.
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(service.merged, [])

      yield* press(task, `head-${number}`, 'cmd_2')
      yield* sweep(task)
      assert.deepStrictEqual(
        service.merged.map((one) => one.number),
        [number],
      )
      assert.deepStrictEqual(yield* newsSent, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a press that can’t be kept comes back in Althar’s words, never the store’s', () => {
    const { service, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      yield* (yield* SqlClient.SqlClient).unsafe(
        `CREATE TRIGGER held BEFORE INSERT ON errands BEGIN SELECT RAISE(ABORT, 'errands: the store said no'); END`,
      )
      yield* press(task, `head-${number}`)
      assert.deepStrictEqual(yield* shown(task), {
        press: 'cmd_1',
        state: 'sent_back',
        reason: 'Althar could not do that, and what it did is in its log. Try again.',
      })
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a push after the press sends it back unmerged, and a press at a head that moved is refused', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      const pushed = service.pushTo(number)
      checks.set(pushed, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(service.merged, [])
      assert.deepStrictEqual(yield* errandOf(task), { state: 'cancelled', reason: sentBack.pushed, messageId: 'press:cmd_1' })

      // Its card still has the head the person saw: the press is taken, and the host's read sends it back behind it.
      yield* press(task, `head-${number}`, 'cmd_2')
      assert.deepStrictEqual(yield* shown(task), { state: 'sent_back', reason: sentBack.pushed, press: 'cmd_2' })
      // One its card has moved past is refused at once.
      const stale = yield* Effect.flip(press(task, 'head-old', 'cmd_3'))
      assert.match(stale.message, /moved on since you saw it/)
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('Don’t merge calls it off, and nothing merges it once green', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      yield* leave(task)
      assert.deepStrictEqual(yield* errandOf(task), { state: 'cancelled', reason: CALLED_OFF, messageId: 'press:cmd_1' })
      assert.isUndefined(yield* shown(task))
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(service.merged, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('goes through the branch’s merge queue where it has one, and Don’t merge takes it out', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      service.mergeQueue()
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      yield* sweep(task)
      assert.deepStrictEqual(service.merged, [])
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(
        service.merged.map((one) => [one.number, one.how]),
        [[number, 'queue']],
      )
      yield* leave(task)
      assert.strictEqual((yield* errandOf(task))?.state, 'cancelled')
      // The host lets go of it too, behind the press.
      yield* until(onHost(service, number), (now) => !now.queued)
      yield* sweep(task)
      assert.isUndefined(yield* shown(task))
      assert.deepStrictEqual(yield* newsSent, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('merges a press plainly at its head on GitHub, whose auto-merge stays on through a later push', () => {
    const { service, checks, number } = host({ autoMerge: true, rulesWait: () => true })
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(
        service.merged.map((one) => [one.number, one.how, one.head]),
        [[number, 'merge', `head-${number}`]],
      )
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('turns the host’s auto-merge on for a press where it is held to the head, as GitLab’s', () => {
    const { service, checks, number } = host({ autoMerge: true, rulesWait: () => true, hosting: { autoMergesAtHead: true } })
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(
        service.merged.map((one) => [one.number, one.how]),
        [[number, 'auto']],
      )
    }).pipe(Effect.provide(layer(service)))
  })
  it.live('merges at once where GitHub’s auto-merge has nothing left to wait for, as gh pr merge --auto does', () => {
    const { service, checks, number } = host({ autoMerge: true })
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(
        service.merged.map((one) => [one.number, one.how]),
        [[number, 'merge']],
      )
      // Landed with that call: the errand is done, not waiting on auto-merge, and no agent was woken for it.
      assert.strictEqual((yield* errandOf(task))?.state, 'done')
      assert.deepStrictEqual(yield* newsSent, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('pushed to or red once the host has it set to merge, it is taken out there first, then sent back', () => {
    const { service, checks, number } = host({ autoMerge: true, rulesWait: () => true, hosting: { autoMergesAtHead: true } })
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(
        service.merged.map((one) => one.how),
        ['auto'],
      )
      const pushed = service.pushTo(number)
      checks.set(pushed, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(yield* onHost(service, number), { queued: false, autoMerge: false })
      assert.deepStrictEqual(yield* errandOf(task), { state: 'cancelled', reason: sentBack.pushed, messageId: 'press:cmd_1' })
      assert.deepStrictEqual(yield* shown(task), { state: 'sent_back', reason: sentBack.pushed, press: 'cmd_1' })
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('red once in the merge queue, it is taken out of the queue and sent back', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      service.mergeQueue()
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      checks.set(`head-${number}`, 'failed')
      yield* sweep(task)
      assert.deepStrictEqual(yield* onHost(service, number), { queued: false, autoMerge: false })
      assert.strictEqual((yield* errandOf(task))?.reason, sentBack.failed)
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a refusal at the head it was pressed at comes back with the host’s reason, not as a push', () => {
    const { service, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      service.failNext('merge', 'rejected', undefined, 422, { message: 'Required status check "deploy" is expected' })
      yield* press(task, `head-${number}`)
      yield* sweep(task)
      assert.deepStrictEqual(service.merged, [])
      const back = yield* shown(task)
      assert.strictEqual(back?.state, 'sent_back')
      assert.match(back?.reason ?? '', /^Not merged: GitHub refused it: Required status check "deploy" is expected\.$/)
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('refuses a pull request that isn’t the task’s, and one on Bitbucket Cloud', () => {
    const { service, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf(working, number)
      const other = Effect.flatMap(MergeLine, (line) =>
        line.press({ projectId: task.projectId, taskId: task.taskId, url: `${HOST}/meridian/api/pull/99`, head: 'x', pressId: 'p' }),
      )
      assert.match((yield* Effect.flip(other)).message, /isn’t this task’s/)
      assert.match(
        (yield* Effect.flip(
          Effect.flatMap(MergeLine, (line) =>
            line.unpress({ projectId: task.projectId, taskId: task.taskId, url: `${HOST}/meridian/api/pull/99`, pressId: 'l' }),
          ),
        )).message,
        /isn’t this task’s/,
      )
      yield* sql`UPDATE external_links SET product = 'bitbucket_cloud' WHERE id = ${task.linkId}`
      const cloud = Effect.flatMap(MergeLine, (line) =>
        line.press({ projectId: task.projectId, taskId: task.taskId, url: task.url, head: `head-${number}`, pressId: 'q' }),
      )
      assert.match((yield* Effect.flip(cloud)).message, /Bitbucket Cloud/)
    }).pipe(Effect.provide(layer(service)))
  })
  it.live('where the host won’t take it out of its queue, Don’t merge says so', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      service.mergeQueue()
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      service.failNext('leaveQueue', 'rejected')
      yield* leave(task)
      const said = yield* until(shown(task), (now) => now?.state === 'sent_back')
      assert.deepStrictEqual(said, {
        state: 'sent_back',
        reason: 'GitHub still has it set to merge: take it out on GitHub.',
        press: 'leave_1',
      })
      assert.deepStrictEqual(yield* onHost(service, number), { queued: true, autoMerge: false })
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('Don’t merge pressed while the press is still on its way keeps nothing, and nothing merges', () => {
    const { service, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      // Green already: a press that slipped through would merge it on the next sweep.
      yield* Effect.flatMap(MergeLine, (line) =>
        line.press({ projectId: task.projectId, taskId: task.taskId, url: task.url, head: `head-${number}`, pressId: 'cmd_1' }),
      )
      yield* leave(task)
      for (let i = 0; i < 3; i += 1) yield* sweep(task)
      assert.deepStrictEqual(service.merged, [])
      assert.notStrictEqual((yield* errandOf(task))?.state, 'open')
      assert.isUndefined(yield* shown(task))
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('on Bitbucket Data Center, whose auto-merge takes no head, it merges plainly once green', () => {
    const { service, checks, number } = host({ product: 'bitbucket_dc' })
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(
        service.merged.map((one) => [one.how, one.head]),
        [['merge', `head-${number}`]],
      )
    }).pipe(Effect.provide(layer(service)))
  })
  it.live('Don’t merge pressed while a step waits on its task’s lock: nothing is written to the host', () => {
    const { service, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      yield* press(task, `head-${number}`)
      const changes = yield* Changes
      const release = yield* Deferred.make<void>()
      const holding = yield* Deferred.make<void>()
      // Something else of the task's holds its lock, as a push would.
      const holder = yield* Effect.forkChild(
        changes.exclusive(task.taskId, Effect.andThen(Deferred.succeed(holding, undefined), Deferred.await(release))),
      )
      yield* Deferred.await(holding)
      const reads = service.calls.filter((one) => one === 'change').length
      const sweeping = yield* Effect.forkChild(sweep(task))
      // The sweep has read it, and the step read it again: it waits on the task's lock to merge.
      yield* until(
        Effect.sync(() => service.calls.filter((one) => one === 'change').length),
        (now) => now >= reads + 2,
      )
      yield* leave(task)
      yield* Deferred.succeed(release, undefined)
      yield* Fiber.join(holder)
      yield* Fiber.join(sweeping)
      assert.deepStrictEqual(service.merged, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a removal the host answered but that couldn’t be read back is said, not taken as done', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      service.mergeQueue()
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      // Its first read goes through; the one after leaving the queue doesn't.
      service.failNext('change', 'unreachable', undefined, undefined, { after: 1 })
      yield* leave(task)
      const said = yield* until(shown(task), (now) => now?.state === 'sent_back')
      assert.deepStrictEqual(said, {
        state: 'sent_back',
        reason: 'Althar couldn’t confirm GitHub took it out: if it’s still set to merge there, it may still merge.',
        press: 'leave_1',
      })
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a press that joined a waiting errand follows it to its end, however that errand ended', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      yield* Effect.flatMap(MergeLine, (line) =>
        line.press({ projectId: task.projectId, taskId: task.taskId, url: task.url, head: `head-${number}`, pressId: 'cmd_2' }),
      )
      // Its join noted, behind the press.
      yield* until(
        sql<{ n: number }>`SELECT count(*) AS n FROM observations WHERE kind = 'press' AND json_extract(payload, '$.errand') IS NOT NULL`,
        (rows) => (rows[0]?.n ?? 0) > 0,
      )
      yield* sweep(task)
      // Ended outside the press's own path, as an agent's errand is: no note of the press's says so.
      yield* sql`UPDATE errands SET state = 'cancelled', reason = 'It was closed on GitHub.' WHERE message_id = 'press:cmd_1'`
      assert.deepStrictEqual(yield* shown(task), { state: 'sent_back', reason: 'It was closed on GitHub.', press: 'cmd_2' })
    }).pipe(Effect.provide(layer(service)))
  })
  it.live('an older Don’t merge the host refused, answered after a newer press, leaves that press waiting', () => {
    let held = false
    const gate = Effect.runSync(Deferred.make<void>())
    const { service, checks, number } = host({
      waitsFor: (method) => (held && method === 'leaveQueue' ? Deferred.await(gate) : Effect.void),
    })
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      service.mergeQueue()
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      // Don't merge: the host takes its time over letting go, and then refuses.
      held = true
      service.failNext('leaveQueue', 'rejected')
      yield* leave(task)
      yield* until(
        Effect.sync(() => service.calls),
        (calls) => calls.includes('leaveQueue'),
      )
      // Pressed again meanwhile: its errand waits for the project's lock, behind the older Don't merge.
      yield* Effect.flatMap(MergeLine, (line) =>
        line.press({ projectId: task.projectId, taskId: task.taskId, url: task.url, head: `head-${number}`, pressId: 'cmd_2' }),
      )
      yield* Deferred.succeed(gate, undefined)
      const now = yield* until(shown(task), (one) => one?.press === 'cmd_2' && one.head !== undefined)
      assert.strictEqual(now?.state, 'waiting')
      assert.strictEqual((yield* errandOf(task))?.state, 'open')
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a press held on its host read, joining a waiting errand after a newer press, leaves the newer press the one said', () => {
    let held = false
    const gate = Effect.runSync(Deferred.make<void>())
    const { service, checks, number } = host({
      waitsFor: (method) => (held && method === 'change' ? Deferred.await(gate) : Effect.void),
    })
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      // A merge waiting already, kept by an earlier press.
      yield* press(task, `head-${number}`, 'cmd_0')
      const pressed = (pressId: string) =>
        Effect.flatMap(MergeLine, (line) =>
          line.press({ projectId: task.projectId, taskId: task.taskId, url: task.url, head: `head-${number}`, pressId }),
        )
      // A's errand is kept behind it: its host read is held.
      held = true
      const reads = service.calls.filter((one) => one === 'change').length
      yield* pressed('cmd_A')
      yield* until(
        Effect.sync(() => service.calls.filter((one) => one === 'change').length),
        (now) => now > reads,
      )
      // B, pressed meanwhile, is noted at once.
      yield* pressed('cmd_B')
      assert.strictEqual((yield* shown(task))?.press, 'cmd_B')
      // A goes on, finds the errand waiting, and doesn't take B's place.
      held = false
      yield* Deferred.succeed(gate, undefined)
      const now = yield* until(shown(task), (one) => one?.press === 'cmd_B' && one.head !== undefined)
      assert.strictEqual(now?.state, 'waiting')
      assert.strictEqual((yield* errandOf(task))?.state, 'open')
    }).pipe(Effect.provide(layer(service)))
  })
})

describe('Merge when checks pass, where the host has moved on behind the press', () => {
  it.live('comes back saying why where the host has it closed, or pushed to, by the time its merge is kept', () => {
    const { service, checks, number } = host()
    const second = service.addPullRequest({ path: ['meridian', 'api'], title: 'Retry refunds again', author: 'you' }).number
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      service.close(number)
      yield* press(task, `head-${number}`)
      assert.deepStrictEqual(yield* shown(task), { state: 'sent_back', reason: `Not merged: PR #${number} was closed.`, press: 'cmd_1' })
      const other = yield* taskOf(working, second)
      service.pushByHand(second)
      yield* press(other, `head-${second}`, 'cmd_2')
      assert.deepStrictEqual(yield* shown(other), { state: 'sent_back', reason: sentBack.pushed, press: 'cmd_2' })
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('keeps nothing for one the host merged by hand meanwhile', () => {
    const { service, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      service.mergeByHand(number)
      yield* Effect.flatMap(MergeLine, (line) =>
        line.press({ projectId: task.projectId, taskId: task.taskId, url: task.url, head: `head-${number}`, pressId: 'cmd_1' }),
      )
      yield* until(
        Effect.sync(() => service.calls.filter((one) => one === 'change').length),
        (n) => n > 0,
      )
      yield* Effect.sleep(Duration.millis(200))
      assert.isUndefined(yield* errandOf(task))
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('refuses at once one Althar has as closed or a draft, saying which', () => {
    const { service, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf(working, number)
      const pressed = Effect.flip(
        Effect.flatMap(MergeLine, (line) =>
          line.press({ projectId: task.projectId, taskId: task.taskId, url: task.url, head: `head-${number}`, pressId: 'cmd_1' }),
        ),
      )
      yield* sql`UPDATE external_links SET snapshot = json_set(snapshot, '$.draft', json('true')) WHERE id = ${task.linkId}`
      assert.strictEqual((yield* pressed).message, 'It’s a draft: mark it ready first.')
      yield* sql`UPDATE external_links SET snapshot = json_set(snapshot, '$.state', 'closed'), state = 'closed' WHERE id = ${task.linkId}`
      assert.strictEqual((yield* pressed).message, 'It isn’t open.')
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('says nothing more once its errand is done, or once a press never kept goes stale', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      yield* sql`UPDATE errands SET state = 'done' WHERE message_id = 'press:cmd_1'`
      assert.isUndefined(yield* shown(task))
      // A press noted long ago, its errand never kept (a restart cut it short): no longer said to wait.
      yield* sql`UPDATE errands SET message_id = 'msg_elsewhere' WHERE message_id = 'press:cmd_1'`
      yield* sql`UPDATE observations SET observed_at = '2020-01-01T00:00:00.000Z' WHERE kind = 'press'`
      assert.isUndefined(yield* shown(task))
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('Don’t merge on one never pressed takes nothing out, and says nothing', () => {
    const { service, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      yield* leave(task)
      yield* until(
        Effect.sync(() => service.calls.filter((one) => one === 'change').length),
        (n) => n > 0,
      )
      yield* Effect.sleep(Duration.millis(200))
      assert.notInclude(service.calls, 'leaveQueue')
      assert.isUndefined(yield* shown(task))
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a cancelled check sends it back saying so', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'cancelled')
      yield* sweep(task)
      assert.strictEqual((yield* until(shown(task), (now) => now?.state === 'sent_back'))?.reason, sentBack.cancelled)
    }).pipe(Effect.provide(layer(service)))
  })
})

/** A note of a press, as the window's press or Don't merge leaves it: written as the line writes its own. */
const noteAs = (task: Task, payload: Readonly<Record<string, unknown>>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`INSERT INTO observations ${sql.insert({
      id: yield* newId(Ids.observation),
      projectId: task.projectId,
      subjectType: 'merge_line',
      subjectId: pressSubject(task.url),
      kind: 'press',
      payload: JSON.stringify({ ...payload, id: `test:${String(payload.press)}:${String(payload.state)}` }),
      source: 'althar',
      observedAt: yield* timestamp,
    })}`
  })

describe('Merge when checks pass, as the person’s last word on it changes', () => {
  it.live('a newer press on its way is never overwritten when the older one’s merge is sent back', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      yield* noteAs(task, { press: 'cmd_9', state: 'asked' })
      checks.set(`head-${number}`, 'failed')
      yield* sweep(task)
      yield* until(errandOf(task), (errand) => errand?.state === 'cancelled')
      assert.deepStrictEqual(yield* shown(task), { state: 'waiting', press: 'cmd_9' })
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a sweep calls off a press’s errand the person took back, and nothing merges', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      // Don't merge noted, its errand not yet called off: as one that came between a read and a write.
      yield* noteAs(task, { press: 'leave_9', state: 'left' })
      checks.set(`head-${number}`, 'passed')
      for (let i = 0; i < 2; i += 1) yield* sweep(task)
      assert.deepStrictEqual(service.merged, [])
      assert.notStrictEqual((yield* errandOf(task))?.state, 'open')
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('Don’t merge on one of two takes only that one out', () => {
    const { service, checks, number } = host()
    const second = service.addPullRequest({ path: ['meridian', 'api'], title: 'Retry refunds again', author: 'you' }).number
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      const other = yield* taskOf(working, second)
      checks.set(`head-${number}`, 'running')
      checks.set(`head-${second}`, 'running')
      yield* press(task, `head-${number}`)
      yield* press(other, `head-${second}`, 'cmd_2')
      yield* leave(task)
      yield* until(
        Effect.sync(() => service.calls.filter((one) => one === 'change').length),
        (n) => n > 2,
      )
      yield* sweep(other)
      assert.strictEqual((yield* errandOf(other))?.state, 'open')
      assert.deepStrictEqual(yield* shown(other), { state: 'waiting', head: `head-${second}`, press: 'cmd_2' })
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a sent-back note without a reason says nothing, and the queue sending it back says so', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      yield* noteAs(task, { press: 'cmd_0', state: 'sent_back' })
      assert.isUndefined(yield* shown(task))
      service.mergeQueue()
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      service.dequeue(number, 'checks')
      for (let i = 0; i < 2; i += 1) yield* sweep(task)
      assert.strictEqual((yield* until(shown(task), (now) => now?.state === 'sent_back'))?.reason, sentBack.queue)
    }).pipe(Effect.provide(layer(service)))
  })
  it.live('a merge waiting without a press noted is said as it stands, and its send-back said to the press that kept it', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      // Its notes gone, as for a press kept before they were: what it waits on still names its press, and its head.
      yield* sql`DELETE FROM observations WHERE kind = 'press'`
      assert.deepStrictEqual(yield* shown(task), { state: 'waiting', head: `head-${number}`, press: 'cmd_1' })
      yield* sql`UPDATE errand_steps SET head = NULL WHERE errand_id IN (SELECT id FROM errands WHERE message_id = 'press:cmd_1')`
      assert.deepStrictEqual(yield* shown(task), { state: 'waiting', press: 'cmd_1' })
      yield* sql`UPDATE errand_steps SET head = ${`head-${number}`} WHERE errand_id IN (SELECT id FROM errands WHERE message_id = 'press:cmd_1')`
      // Sent back, it is said to the press that kept it.
      checks.set(`head-${number}`, 'failed')
      yield* sweep(task)
      assert.deepStrictEqual(yield* until(shown(task), (now) => now?.state === 'sent_back'), {
        state: 'sent_back',
        reason: sentBack.failed,
        press: 'cmd_1',
      })
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('an agent’s merge waiting on it is said to wait, with no press of the person’s named', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      yield* sql`DELETE FROM observations WHERE kind = 'press'`
      yield* sql`UPDATE errands SET message_id = 'msg_01a2000000000000000000000000000a' WHERE message_id = 'press:cmd_1'`
      assert.deepStrictEqual(yield* shown(task), { state: 'waiting', head: `head-${number}` })
    }).pipe(Effect.provide(layer(service)))
  })
  it.live('one that comes to conflict with its branch is sent back, saying so', () => {
    let clashing = false
    const { service, checks, number } = host({ conflictsOf: () => clashing })
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      clashing = true
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      assert.strictEqual((yield* until(shown(task), (now) => now?.state === 'sent_back'))?.reason, sentBack.conflict('main'))
      assert.deepStrictEqual(service.merged, [])
    }).pipe(Effect.provide(layer(service)))
  })
  it.live('red in the merge queue, where the queue won’t let go of it, says it may still merge there', () => {
    const { service, checks, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      service.mergeQueue()
      const task = yield* taskOf(working, number)
      checks.set(`head-${number}`, 'running')
      yield* press(task, `head-${number}`)
      checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      checks.set(`head-${number}`, 'failed')
      service.failNext('leaveQueue', 'rejected')
      yield* sweep(task)
      assert.match((yield* errandOf(task))?.reason ?? '', /GitHub still has it set to merge: take it out on GitHub\.$/)
    }).pipe(Effect.provide(layer(service)))
  })
})

/** Every check named, passed. */
const green = (...names: ReadonlyArray<string>) => names.map((name) => ({ name, state: 'passed' as const }))

describe('Merge when checks pass, while its host has it', () => {
  it.live('one to end or step out of line is taken out of its host’s queue first, and only then said not merged', () => {
    let clashing = false
    const { service, checks, number } = host({ conflictsOf: () => clashing })
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      service.mergeQueue()
      const task = yield* taskOf(working, number)
      yield* press(task, `head-${number}`)
      yield* sweep(task)
      assert.isTrue((yield* onHost(service, number)).queued)
      clashing = true
      // The host doesn't answer: nothing is said of it, and it is asked again.
      service.failNext('leaveQueue', 'unreachable')
      yield* sweep(task)
      assert.strictEqual((yield* errandOf(task))?.state, 'open')
      assert.strictEqual((yield* shown(task))?.state, 'waiting')
      yield* sweep(task)
      assert.deepStrictEqual(yield* onHost(service, number), { queued: false, autoMerge: false })
      assert.strictEqual((yield* shown(task))?.reason, sentBack.conflict('main'))
      // Put back in, and its host won't let go: said so, never as not merged.
      clashing = false
      yield* press(task, `head-${number}`, 'cmd_2')
      yield* sweep(task)
      assert.isTrue((yield* onHost(service, number)).queued)
      checks.set(`head-${number}`, 'passed')
      clashing = true
      service.failNext('leaveQueue', 'rejected')
      yield* sweep(task)
      assert.strictEqual((yield* shown(task))?.reason, 'It conflicts with main. GitHub still has it set to merge: take it out on GitHub.')
    }).pipe(Effect.provide(layer(service)))
  })
})

describe('Merge when checks pass, before every check has reported', () => {
  const reporting = (requires: ReadonlyArray<string> | null) => {
    const ran = new Map<string, ReadonlyArray<{ name: string; state: 'passed' }>>()
    const service = makeFakeService({
      checksFor: (_number, sha) => ran.get(sha) ?? [],
      rulesOf: () => ({ requiredChecks: requires, needs: [] }),
    })
    service.addRepository(['meridian', 'api'])
    const number = service.addPullRequest({ path: ['meridian', 'api'], title: 'Retry refunds', author: 'you' }).number
    return { service, ran, number }
  }
  /** As though it was pushed, and pressed, longer ago than its checks take to appear. */
  const longAgo = Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`UPDATE observations SET observed_at = '2000-01-01T00:00:00.000Z' WHERE subject_type = 'merge_line' AND kind = 'head'`
    yield* sql`UPDATE errands SET created_at = '2000-01-01T00:00:00.000Z'`
  })
  const merged = (service: FakeService) => service.merged.map((one) => one.number)

  it.live('it waits for each check its host requires, however long', () => {
    const { service, ran, number } = reporting(['test', 'e2e'])
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const task = yield* taskOf(working, number)
      ran.set(`head-${number}`, green('test'))
      yield* press(task, `head-${number}`)
      yield* longAgo
      yield* sweep(task)
      yield* sweep(task)
      assert.deepStrictEqual(merged(service), [])
      assert.strictEqual((yield* shown(task))?.state, 'waiting')
      ran.set(`head-${number}`, green('test', 'e2e'))
      yield* sweep(task)
      assert.deepStrictEqual(merged(service), [number])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('where none is required it waits for those of the head before, and says which never ran instead of merging', () => {
    const { service, ran, number } = reporting(null)
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf(working, number)
      // The checks of its first commits, as its task heard them; then a push, whose quick check is green at once.
      const first = `head-${number}`
      ran.set(first, green('lint', 'e2e'))
      yield* sql`INSERT INTO observations ${sql.insert({ id: yield* newId(Ids.observation), projectId: task.projectId, subjectType: 'external_link', subjectId: task.linkId, kind: 'checks', payload: JSON.stringify({ id: `checks:${first}`, sha: first, outcome: 'passed' }), source: 'github', observedAt: yield* timestamp })}`
      const head = service.pushTo(number)
      yield* sql`UPDATE external_links SET snapshot = json_set(snapshot, '$.headSha', ${head}) WHERE id = ${task.linkId}`
      ran.set(head, green('lint'))
      yield* press(task, head)
      yield* sweep(task)
      assert.deepStrictEqual(merged(service), [])
      assert.strictEqual((yield* shown(task))?.state, 'waiting')
      yield* longAgo
      yield* sweep(task)
      assert.deepStrictEqual(merged(service), [])
      assert.strictEqual((yield* shown(task))?.reason, sentBack.missing(['e2e']))
      // Pressed again on the head as it stands, the person takes it as it is.
      ran.set(head, green('lint'))
      yield* press(task, head, 'cmd_2')
      yield* sweep(task)
      assert.deepStrictEqual(merged(service), [number])
    }).pipe(Effect.provide(layer(service)))
  })
})

describe('Merge when checks pass, over a stop', () => {
  const database = () => join(mkdtempSync(join(tmpdir(), 'althar-presses-')), 'althar.db')

  it.live('a press a stop cut short comes back as Althar starts, saying so', () => {
    let held = false
    const { service, number } = host({ waitsFor: (method) => (held && method === 'change' ? Effect.never : Effect.void) })
    const { working } = hosted(['meridian', 'api'])
    const at = database()
    return Effect.gen(function* () {
      const task = yield* Effect.gen(function* () {
        const task = yield* taskOf(working, number)
        held = true
        yield* Effect.flatMap(MergeLine, (line) => line.press({ ...task, head: `head-${number}`, pressId: 'cmd_1' }))
        return task
      }).pipe(Effect.provide(layer(service, at)))
      held = false
      const said = yield* until(shown(task), (now) => now?.state === 'sent_back').pipe(Effect.provide(layer(service, at)))
      assert.strictEqual(said?.reason, 'Althar stopped before it could keep this. Press Merge when checks pass again.')
    })
  })

  it.live('a Don’t merge a stop cut short takes it out of its host’s queue as Althar starts', () => {
    let held = false
    const { service, number } = host({ waitsFor: (method) => (held && method === 'change' ? Effect.never : Effect.void) })
    const { working } = hosted(['meridian', 'api'])
    const at = database()
    return Effect.gen(function* () {
      yield* Effect.gen(function* () {
        service.mergeQueue()
        const task = yield* taskOf(working, number)
        yield* press(task, `head-${number}`)
        yield* sweep(task)
        held = true
        yield* leave(task)
      }).pipe(Effect.provide(layer(service, at)))
      held = false
      assert.isTrue((yield* onHost(service, number)).queued)
      yield* until(onHost(service, number), (now) => !now.queued).pipe(Effect.provide(layer(service, at)))
    })
  })
})

describe('Merge when checks pass, after a lost answer', () => {
  it.live('a new press is asked for once the one before can no longer land', () => {
    const { service, number } = host()
    const { working } = hosted(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf(working, number)
      yield* press(task, `head-${number}`)
      service.failNext('merge', 'unreachable')
      yield* sweep(task)
      assert.deepStrictEqual(service.merged, [])
      yield* leave(task)
      yield* press(task, `head-${number}`, 'cmd_2')
      yield* sweep(task)
      assert.deepStrictEqual(service.merged, [])
      yield* sql`UPDATE mutation_receipts SET created_at = '2000-01-01T00:00:00.000Z' WHERE operation = 'merge_pull_request'`
      yield* sweep(task)
      assert.strictEqual(service.merged.length, 1)
    }).pipe(Effect.provide(layer(service)))
  })
})
