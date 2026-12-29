import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { CheckState } from '@althar/connectors'
import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { byChange, changeKeyOf, type ChangeSummary } from '@althar/contracts'
import { Ids, newId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ToolAccess } from '../../src/agents/tools/toolServer'
import { Connections } from '../../src/connections/connections'
import { errandRecords } from '../../src/connections/errands/errands'
import { carriesMerge, errandCardLines } from '../../src/connections/errands/errandWords'
import { MergeLine } from '../../src/coordinator/mergeLine'
import { Queries } from '../../src/read/queries/queries'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import { Instance } from '../../src/store/instance/instance'
import { snapshotColumns } from '../../src/store/records/linkSnapshots'
import { timestamp } from '../../src/store/records/records'
import { Projects } from '../../src/workspace/projects/projects'
import { callTool, fakeConnectors, HOST, repository, runtime, until } from '../support/support'

/*
 * One merge of a task is of all its pull requests: kept by the task's name, it binds each of them in the order its card shows
 * them, and the line merges one after another; a step kept after it runs once the last is in. Where one can't go on, the
 * task's card says why beside its Merge, and never reads as merging. The line is swept here by hand, and each turn is put in the
 * store as Althar records one, with no agent.
 */

/** The fake host with the app's repository and its phone's. */
const host = () => {
  const checks = new Map<string, CheckState>()
  const service = makeFakeService({
    webUrl: HOST,
    checksFor: (_number, sha) => [{ name: 'test', state: checks.get(sha) ?? 'passed' }],
    checksOn: (sha) => [{ name: 'post-merge', state: checks.get(sha) ?? 'passed' }],
  })
  service.addRepository(['meridian', 'api'])
  const phone = service.addRepository(['meridian', 'phone'])
  const pull = (path: 'api' | 'phone', title: string, more: { readonly draft?: boolean; readonly target?: string } = {}) =>
    service.addPullRequest({ path: ['meridian', path], title, author: 'you', ...more }).number
  /** The phone's repository takes only merge commits. */
  const phoneOnlyMerges = () => Object.assign(phone, { merges: ['merge'] })
  return { service, checks, pull, phoneOnlyMerges }
}

const layer = (service: FakeService) =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        ':memory:',
        {},
        { connectors: fakeConnectors({ github: service }), signedOut: ['claude-code'], mergeLineEvery: Duration.infinity },
      ),
    ),
  )

/** A folder of both repositories, each a clone of its own on the host. */
const folder = () => {
  const at = mkdtempSync(join(tmpdir(), 'althar-both-'))
  for (const name of ['api', 'phone']) {
    execFileSync('git', ['clone', '-q', '--', repository(), join(at, name)])
    execFileSync('git', ['remote', 'set-url', 'origin', `${HOST}/meridian/${name}.git`], { cwd: join(at, name) })
  }
  return at
}

/** A task of the project of both repositories, following the pull requests given, opened in that order, and its lead. */
const taskOf = (pulls: ReadonlyArray<readonly ['api' | 'phone', number]>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const projects = yield* Projects
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const at = folder()
    const project = yield* projects.open({
      envelope: yield* Runtime.envelope('project.open', {}),
      path: at,
      repositories: [join(at, 'api'), join(at, 'phone')],
    })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', { title: 'Retry refunds' }),
      projectId: project.projectId,
      title: 'Retry refunds',
      repositories: ['api', 'phone'],
    })
    const [row] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${task.taskId}`
    const [connection] = yield* sql<{ id: string }>`SELECT id FROM connections WHERE product = 'github' LIMIT 1`
    const follow = (path: 'api' | 'phone', number: number, index: number) =>
      Effect.gen(function* () {
        const url = `${HOST}/meridian/${path}/pull/${number}`
        const opened = `2026-11-02T10:0${index}:00.000Z`
        yield* sql`INSERT INTO external_links ${sql.insert({ id: yield* newId(Ids.externalLink), projectId: project.projectId, taskId: task.taskId, connectionId: connection?.id ?? null, product: 'github', kind: 'change', externalId: String(number), ref: String(number), key: String(number), url, ...snapshotColumns({ number, title: 'Retry refunds', url, state: 'open', draft: false, headSha: `head-${number}`, additions: null, deletions: null, changedFiles: null, checks: null, target: 'main', words: { noun: 'pull request', short: 'PR', prefix: '#' }, repository: ['meridian', path] }), listening: 1, createdAt: opened, updatedAt: opened })}`
      })
    for (const [index, [path, number]] of pulls.entries()) yield* follow(path, number, index)
    const sessionId = yield* newId(Ids.providerSession)
    const now = yield* timestamp
    yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: project.projectId, threadId: task.threadId, agentId: 'missing', state: 'completed', startedAt: now, endedAt: now })}`
    const lead: ToolAccess = { role: 'lead', projectId: project.projectId, threadId: task.threadId, sessionId, taskId: task.taskId }
    return { lead, taskId: task.taskId, threadId: task.threadId, slug: row?.slug ?? '', follow }
  })

type Task = Effect.Success<ReturnType<typeof taskOf>>

const turn = ({ lead }: Task, origin: 'person' | 'news', body = 'Merge it once it’s green') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${lead.threadId} AND state = 'delivered'`
    const accepted = yield* (yield* Sessions).send({
      envelope: yield* Runtime.envelope('thread.send', {}),
      threadId: lead.threadId,
      body,
      sender: origin === 'person' ? { kind: 'window' } : { kind: 'internal' },
      origin: origin === 'person' ? 'system' : 'news',
    })
    const turnId = yield* newId(Ids.turnDelivery)
    yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: lead.projectId, threadId: lead.threadId, providerSessionId: lead.sessionId, controllerGeneration: 1, state: 'delivered', origin, requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
    yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: lead.projectId, deliveryId: turnId, userInputId: accepted.inputId, position: 1 })}`
    return accepted.inputId
  })

const sweep = (task: Task) => Effect.flatMap(MergeLine, (line) => line.tick(task.lead.projectId))

/** "Merge it once it's green", kept by the task's name, and the tag after it where one is asked. */
const keep = (task: Task, tag?: string, more: { readonly request?: object; readonly tagFirst?: boolean; readonly on?: string } = {}) =>
  Effect.gen(function* () {
    const { slug } = task
    const on = more.on ?? 'meridian/api'
    const message = yield* turn(task, 'person')
    const kept = yield* callTool(task.lead, 'keep_errand', {
      message,
      steps: [
        ...(more.tagFirst === true
          ? [
              {
                key: 'before',
                tool: 'push_tag',
                taskId: slug,
                target: `${on} tag rc`,
                request: { tag: 'rc', commit: 'main' },
                waits: [{ kind: 'post-merge', target: 'meridian/api main' }],
              },
            ]
          : []),
        {
          key: 'merge',
          tool: 'merge_pull_request',
          taskId: slug,
          target: `task:${slug}`,
          request: more.request ?? {},
          waits: [{ kind: 'task_pull_request', target: slug }],
        },
        ...(tag === undefined
          ? []
          : [
              {
                key: 'tag',
                tool: 'push_tag',
                taskId: slug,
                target: `${on} tag ${tag}`,
                request: { tag, commit: `task:${slug}` },
                waits: [{ kind: 'task_merged', target: slug }],
              },
            ]),
      ],
    })
    assert.match(kept, /^errand_/)
    return kept
  })

/** Takes the errand's step in a turn its news started, as its lead does once woken. */
const take = (task: Task, errand: string, step: string) =>
  Effect.gen(function* () {
    yield* turn(task, 'news', 'Althar’s merge line')
    return yield* callTool(task.lead, 'merge_pull_request', { errand, step })
  })

const steps = (errand: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return (yield* sql<{ stepKey: string; target: string; head: string | null; state: string }>`
      SELECT step_key, target, head, state FROM errand_steps WHERE errand_id = ${errand} ORDER BY position`).map((row) => [
      row.stepKey,
      row.target.replace(`${HOST}/meridian/`, '').replace(/^task:.*/, 'task'),
      row.head,
      row.state,
    ])
  })

const news = (task: Task) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return (yield* sql<{ body: string }>`
      SELECT body FROM user_inputs WHERE thread_id = ${task.threadId} AND input_origin = 'news' ORDER BY sequence`).map((row) => row.body)
  })

/** What its change card says under each pull request, and whether Althar carries the merge, so it isn't the person's. */
const shown = (task: Task) =>
  Effect.gen(function* () {
    const read = yield* Effect.orDie((yield* Queries).thread(task.threadId))
    const changes = read.task?.changes ?? []
    const records = yield* errandRecords({ taskId: task.taskId })
    const first: ChangeSummary | null = changes.find((one) => one.state === 'open') ?? null
    return {
      says: changes.map((one) => [one.number, one.whenGreen?.state ?? null, one.whenGreen?.reason ?? null]),
      carried: carriesMerge(records, first),
      line: errandCardLines(records, first === null ? null : { ...first, short: `#${first.number}` }),
    }
  })

describe('a merge kept for a task of two pull requests', () => {
  it.live('both green: merges the first its card shows, then the other, and tags once both are in', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const errand = yield* keep(task, 'v1.0.0')
      // Kept, and not read yet: on its way, both of them.
      const before = yield* shown(task)
      assert.deepStrictEqual(before.says, [
        [api, 'waiting', null],
        [phone, 'waiting', null],
      ])
      assert.isTrue(before.carried)

      yield* sweep(task)
      assert.deepStrictEqual(yield* steps(errand), [
        ['merge', `api/pull/${api}`, `head-${api}`, 'waiting'],
        ['merge-2', `phone/pull/${phone}`, `head-${phone}`, 'waiting'],
        ['tag', 'meridian/api tag v1.0.0', null, 'waiting'],
      ])
      assert.include((yield* news(task)).at(-1), `errand "${errand}" and step "merge"`)
      assert.match(yield* take(task, errand, 'merge'), /^Merged PR #1 at head-1 into main/)
      // The tag waits for the other.
      yield* sweep(task)
      const heard = (yield* news(task)).at(-1) ?? ''
      assert.include(heard, `errand "${errand}" and step "merge-2"`)
      assert.notInclude(heard, 'push_tag')
      assert.deepStrictEqual(service.tagsPushed, [])
      assert.match(yield* take(task, errand, 'merge-2'), /^Merged PR #2 at head-2 into main/)
      assert.deepStrictEqual(
        service.merged.map((one) => one.number),
        [api, phone],
      )

      yield* sweep(task)
      const said = (yield* news(task)).at(-1) ?? ''
      assert.include(said, `Errand ${errand}, step tag`)
      yield* turn(task, 'news', said)
      // On the one that landed in the tag's own repository.
      assert.match(
        yield* callTool(task.lead, 'push_tag', {
          tag: 'v1.0.0',
          commit: `task:${task.slug}`,
          repository: 'meridian/api',
          errand,
          step: 'tag',
        }),
        /^Pushed the tag v1\.0\.0 on merge-1 on meridian\/api/,
      )
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('one merged with the other queued: still on its way, and the tag waits for the other', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      service.mergeQueue()
      const errand = yield* keep(task, 'v1.0.0')
      yield* sweep(task)
      assert.match(yield* take(task, errand, 'merge'), /merge queue at head-1/)
      service.mergeByHand(api)
      yield* sweep(task)
      // Landed, its step still to be taken: the other is on its way all the while.
      assert.deepStrictEqual((yield* shown(task)).says.at(-1), [phone, 'waiting', null])
      assert.match(yield* take(task, errand, 'merge'), /is merged into main/)
      yield* sweep(task)
      assert.match(yield* take(task, errand, 'merge-2'), /merge queue at head-2/)
      yield* sweep(task)
      const now = yield* shown(task)
      assert.deepStrictEqual(now.says, [
        [api, null, null],
        [phone, 'waiting', null],
      ])
      assert.isTrue(now.carried)
      assert.deepStrictEqual(service.tagsPushed, [])
      assert.isFalse((yield* news(task)).some((body) => body.includes('push_tag')))
      service.mergeByHand(phone)
      yield* sweep(task)
      assert.match(yield* take(task, errand, 'merge-2'), /is merged into main/)
      yield* sweep(task)
      assert.include((yield* news(task)).at(-1), `Errand ${errand}, step tag`)
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('one refused: its card says why, the other isn’t said to merge, and the task is the person’s', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const errand = yield* keep(task)
      yield* sweep(task)
      service.failNext('merge', 'rejected', undefined, 405, { message: 'At least one approving review is required' })
      assert.match(yield* take(task, errand, 'merge'), /refused to merge PR #1/)
      const now = yield* shown(task)
      assert.deepStrictEqual(now.says, [
        [api, 'sent_back', 'Not merged: GitHub refused to merge it: At least one approving review is required.'],
        [phone, null, null],
      ])
      assert.isFalse(now.carried)
      assert.deepStrictEqual(service.merged, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('the first red: says its checks failed, and goes on by itself once they pass', () => {
    const { service, checks, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    checks.set(`head-${api}`, 'failed')
    return Effect.gen(function* () {
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const errand = yield* keep(task)
      yield* sweep(task)
      const red = yield* shown(task)
      assert.deepStrictEqual(red.says, [
        [api, 'sent_back', 'Not merged: its checks failed.'],
        [phone, null, null],
      ])
      assert.isFalse(red.carried)
      assert.deepStrictEqual(red.line, ['Not merged: its checks failed'])
      checks.set(`head-${api}`, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual((yield* shown(task)).says, [
        [api, 'waiting', null],
        [phone, 'waiting', null],
      ])
      assert.include((yield* news(task)).at(-1), `errand "${errand}" and step "merge"`)
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('one still a draft: merges neither until both are ready, saying which it waits for', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry', { draft: true })]
    return Effect.gen(function* () {
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const errand = yield* keep(task)
      yield* sweep(task)
      assert.deepStrictEqual(yield* steps(errand), [['merge', 'task', null, 'waiting']])
      const now = yield* shown(task)
      assert.deepStrictEqual(now.says, [
        [api, 'sent_back', 'Not merged: PR #2 is a draft.'],
        [phone, null, null],
      ])
      assert.isFalse(now.carried)
      yield* service.markReady(
        yield* service.repository(['meridian', 'phone']),
        yield* service.change(yield* service.repository(['meridian', 'phone']), phone),
      )
      yield* sweep(task)
      assert.lengthOf(yield* steps(errand), 2)
      assert.isTrue((yield* shown(task)).carried)
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('its host not answering: says so in words, with Merge there, and binds once it answers', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const errand = yield* keep(task)
      service.failNext('change', 'unreachable')
      yield* sweep(task)
      const now = yield* shown(task)
      assert.deepStrictEqual(now.says[0], [api, 'sent_back', 'Not merged: Althar couldn’t read this task’s pull requests.'])
      assert.isFalse(now.carried)
      yield* sweep(task)
      assert.lengthOf(yield* steps(errand), 2)
      assert.isTrue((yield* shown(task)).carried)
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('all of them closed puts it on hold; one closed beside an open one is left out', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const errand = yield* keep(task)
      service.close(api)
      yield* sweep(task)
      assert.deepStrictEqual(yield* steps(errand), [['merge', `phone/pull/${phone}`, `head-${phone}`, 'waiting']])

      const gone = yield* keep(task)
      service.close(phone)
      yield* sql`UPDATE errands SET state = 'cancelled' WHERE id = ${errand}`
      yield* sweep(task)
      const [row] = yield* sql<{ state: string; reason: string }>`SELECT state, reason FROM errands WHERE id = ${gone}`
      assert.deepStrictEqual(row, { state: 'paused', reason: 'The task’s pull requests were closed before their merge.' })
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('one that replaces a closed one merges in its place, as the card shows it', () => {
    const { service, pull } = host()
    const [old, phone, again] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry'), pull('api', 'Retry refunds again')]
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf([
        ['api', old],
        ['phone', phone],
        ['api', again],
      ])
      service.close(old)
      const closed = yield* sql<{ snapshot: string }>`SELECT snapshot FROM external_links WHERE ref = ${String(old)}`
      const was = JSON.parse(closed[0]?.snapshot ?? '{}') as Parameters<typeof snapshotColumns>[0]
      yield* sql`UPDATE external_links SET ${sql.update({ ...snapshotColumns({ ...was, state: 'closed' }), listening: 0 })} WHERE ref = ${String(old)}`
      const errand = yield* keep(task)
      yield* sweep(task)
      assert.deepStrictEqual(yield* steps(errand), [
        ['merge', `api/pull/${again}`, `head-${again}`, 'waiting'],
        ['merge-2', `phone/pull/${phone}`, `head-${phone}`, 'waiting'],
      ])
      // The card's own order, by the same rule.
      const read = yield* Effect.orDie((yield* Queries).thread(task.threadId))
      const card = byChange(read.task?.changes ?? [], (one) =>
        changeKeyOf({ changeId: one.change?.id, slug: one.slug, repository: one.repository }),
      ).flatMap((all) => all.filter((one) => one.state === 'open').map((one) => one.number))
      assert.deepStrictEqual(card, [again, phone])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('after a step that isn’t a merge, waiting or on hold: not said to be merging, nor given that step’s reason', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const errand = yield* keep(task, undefined, { tagFirst: true })
      const says = [
        [api, null, null],
        [phone, null, null],
      ]
      const waiting = yield* shown(task)
      assert.deepStrictEqual(waiting.says, says)
      assert.isFalse(waiting.carried)
      yield* sql`UPDATE errands SET state = 'paused', reason = 'The tag is there already.' WHERE id = ${errand}`
      const held = yield* shown(task)
      assert.deepStrictEqual(held.says, says)
      assert.isFalse(held.carried)
      // The tag in, the merge is next, and on its way.
      yield* sql`UPDATE errands SET state = 'open', reason = NULL WHERE id = ${errand}`
      yield* sql`UPDATE errand_steps SET state = 'done' WHERE errand_id = ${errand} AND step_key = 'before'`
      assert.isTrue((yield* shown(task)).carried)
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('a way one repository doesn’t allow: merges neither in another, says where, and lets the person press Merge', () => {
    const { service, pull, phoneOnlyMerges } = host()
    phoneOnlyMerges()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const errand = yield* keep(task, undefined, { request: { method: 'squash' } })
      yield* sweep(task)
      const [row] = yield* sql<{ state: string; reason: string }>`SELECT state, reason FROM errands WHERE id = ${errand}`
      assert.deepStrictEqual(row, { state: 'paused', reason: 'meridian/phone doesn’t allow squash: it allows merge.' })
      const now = yield* shown(task)
      assert.deepStrictEqual(now.says[0], [api, null, null])
      assert.strictEqual(now.says[1]?.[1], 'sent_back')
      assert.include(now.says[1]?.[2], 'meridian/phone doesn’t allow squash')
      assert.isFalse(now.carried)
      yield* sweep(task)
      assert.deepStrictEqual(service.merged, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('both in before it names any: a tag after it finds the one that landed in its own repository, either of them', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const errands = [yield* keep(task, 'v1.0.0'), yield* keep(task, 'v2.0.0', { on: 'meridian/phone' })]
      service.mergeByHand(api)
      service.mergeByHand(phone)
      yield* sweep(task)
      yield* sweep(task)
      for (const [errand, tag, on] of [
        [errands[0] ?? '', 'v1.0.0', 'meridian/api'],
        [errands[1] ?? '', 'v2.0.0', 'meridian/phone'],
      ] as const) {
        const [merge] = yield* sql<{ state: string }>`SELECT state FROM errand_steps WHERE errand_id = ${errand} AND step_key = 'merge'`
        if (merge?.state === 'waiting') yield* take(task, errand, 'merge')
        yield* turn(task, 'news', 'The tag is next')
        const said = yield* callTool(task.lead, 'push_tag', { tag, commit: `task:${task.slug}`, repository: on, errand, step: 'tag' })
        assert.include(said, `Pushed the tag ${tag} on merge-`)
        assert.include(said, `on ${on}`)
      }
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('says which wait as one merge, and Don’t merge leaves one asked for on its own', () => {
    const { service, checks, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    for (const number of [api, phone]) checks.set(`head-${number}`, 'running')
    return Effect.gen(function* () {
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const errandsOf = Effect.gen(function* () {
        const read = yield* Effect.orDie((yield* Queries).thread(task.threadId))
        return (read.task?.changes ?? []).map((one) => one.whenGreen?.errand)
      })
      const line = yield* MergeLine
      const at = { projectId: task.lead.projectId, taskId: task.taskId }
      const whole = yield* keep(task)
      yield* sweep(task)
      assert.deepStrictEqual(yield* errandsOf, [whole, whole])
      yield* line.unpress({ ...at, url: `${HOST}/meridian/api/pull/${api}`, pressId: 'leave_1' })
      // Each asked for alone, by a message of its own.
      const alone: Array<string> = []
      for (const [path, number] of [
        ['api', api],
        ['phone', phone],
      ] as const) {
        const message = yield* turn(task, 'person', `Merge ${path} once it’s green`)
        yield* callTool(task.lead, 'merge_pull_request', {
          message,
          pull_request: `${HOST}/meridian/${path}/pull/${number}`,
          head: `head-${number}`,
        })
      }
      alone.push(...(yield* errandsOf).flatMap((one) => (one === undefined ? [] : [one])))
      assert.strictEqual(new Set(alone).size, 2)
      yield* line.unpress({ ...at, url: `${HOST}/meridian/api/pull/${api}`, pressId: 'leave_2' })
      assert.deepStrictEqual(yield* errandsOf, [undefined, alone[1]])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('Don’t merge on one waiting in two merges at once calls off the one its card shows, and the other goes on', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      service.mergeQueue()
      const url = `${HOST}/meridian/api/pull/${api}`
      const waitsIn = Effect.gen(function* () {
        const read = yield* Effect.orDie((yield* Queries).thread(task.threadId))
        return (read.task?.changes ?? []).map((one) => one.whenGreen?.errand)
      })
      const states = Effect.map(sql<{ id: string; state: string }>`SELECT id, state FROM errands`, (rows) =>
        Object.fromEntries(rows.map((row) => [row.id, row.state])),
      )
      const queued = Effect.gen(function* () {
        const repository = yield* service.repository(['meridian', 'api'])
        return (yield* service.change(repository, api, { queue: true })).queued === true
      })
      // The whole task's, with a tag after it, and then api asked for alone, which puts it in its queue.
      const whole = yield* keep(task, 'v1.0.0')
      yield* sweep(task)
      const message = yield* turn(task, 'person', 'Merge api now')
      yield* callTool(task.lead, 'merge_pull_request', { message, pull_request: url, head: `head-${api}` })
      const [alone] = yield* waitsIn
      assert.isDefined(alone)
      assert.notStrictEqual(alone, whole)
      assert.deepStrictEqual(yield* waitsIn, [alone, whole])
      assert.isTrue(yield* queued)

      const leave = (errand: string, pressId: string) =>
        Effect.flatMap(MergeLine, (line) => line.unpress({ projectId: task.lead.projectId, taskId: task.taskId, url, pressId, errand }))
      yield* leave(alone ?? '', 'leave_1')
      // Under the project's lock, as what Don't merge does with the host is: done once this has been.
      yield* sweep(task)
      assert.deepStrictEqual(yield* states, { [whole]: 'open', [alone ?? '']: 'cancelled' })
      assert.deepStrictEqual(yield* waitsIn, [whole, whole])
      assert.lengthOf(
        (yield* steps(whole)).filter(([, , , state]) => state === 'waiting'),
        3,
      )
      // The whole task's wants it there still.
      assert.isTrue(yield* queued)

      yield* leave(whole, 'leave_2')
      assert.deepStrictEqual(yield* states, { [whole]: 'cancelled', [alone ?? '']: 'cancelled' })
      yield* until(queued, (now) => !now)
      assert.deepStrictEqual(yield* waitsIn, [undefined, undefined])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('Don’t merge on the whole task’s leaves a Merge when checks pass pressed on one of them, which still merges it', () => {
    const { service, checks, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    for (const number of [api, phone]) checks.set(`head-${number}`, 'running')
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const url = `${HOST}/meridian/api/pull/${api}`
      const line = yield* MergeLine
      const at = { projectId: task.lead.projectId, taskId: task.taskId, url }
      yield* line.press({ ...at, head: `head-${api}`, pressId: 'cmd_1' })
      const pressed = yield* until(
        Effect.map(sql<{ id: string }>`SELECT id FROM errands`, (rows) => rows[0]?.id),
        (id) => id !== undefined,
      )
      const whole = yield* keep(task)
      yield* sweep(task)
      yield* line.unpress({ ...at, pressId: 'leave_1', errand: whole })
      yield* sweep(task)
      const state = (errand: string) =>
        Effect.map(sql<{ state: string }>`SELECT state FROM errands WHERE id = ${errand}`, (rows) => rows[0]?.state)
      assert.strictEqual(yield* state(whole), 'cancelled')
      assert.strictEqual(yield* state(pressed ?? ''), 'open')
      for (const number of [api, phone]) checks.set(`head-${number}`, 'passed')
      yield* sweep(task)
      assert.deepStrictEqual(
        service.merged.map((one) => one.number),
        [api],
      )
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('Don’t merge on the second calls the whole errand off, before it names any and after', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const leave = (pressId: string) =>
        Effect.flatMap(MergeLine, (line) =>
          line.unpress({
            projectId: task.lead.projectId,
            taskId: task.taskId,
            url: `${HOST}/meridian/phone/pull/${phone}`,
            pressId,
          }),
        )
      const state = (errand: string) =>
        Effect.map(sql<{ state: string }>`SELECT state FROM errands WHERE id = ${errand}`, (rows) => rows[0]?.state)
      const unbound = yield* keep(task)
      yield* leave('leave_1')
      assert.strictEqual(yield* state(unbound), 'cancelled')
      const bound = yield* keep(task)
      yield* sweep(task)
      yield* leave('leave_2')
      assert.strictEqual(yield* state(bound), 'cancelled')
      assert.isFalse((yield* shown(task)).carried)
    }).pipe(Effect.provide(layer(service)))
  })
})

describe('a lead asked to merge its own task of several pull requests', () => {
  it.live('names none, and merges them all, one after another', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const message = yield* turn(task, 'person')
      assert.match(yield* callTool(task.lead, 'merge_pull_request', { message }), /^Merged PR #1 at head-1 into main/)
      const [errand] = yield* sql<{ id: string }>`SELECT id FROM errands`
      yield* sweep(task)
      assert.match(yield* take(task, errand?.id ?? '', 'merge-2'), /^Merged PR #2 at head-2 into main/)
      assert.deepStrictEqual(
        service.merged.map((one) => one.number),
        [api, phone],
      )
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('refuses a way one of their repositories doesn’t allow, keeping and merging nothing', () => {
    const { service, pull, phoneOnlyMerges } = host()
    phoneOnlyMerges()
    const [api, phone] = [pull('api', 'Retry refunds'), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const message = yield* turn(task, 'person', 'Squash it')
      assert.include(
        yield* callTool(task.lead, 'merge_pull_request', { message, method: 'squash' }),
        'meridian/phone doesn’t allow squash: it allows merge.',
      )
      assert.lengthOf(yield* sql`SELECT id FROM errands`, 0)
      assert.deepStrictEqual(service.merged, [])
    }).pipe(Effect.provide(layer(service)))
  })

  it.live('keeps the merge where one is still a draft', () => {
    const { service, pull } = host()
    const [api, phone] = [pull('api', 'Retry refunds', { draft: true }), pull('phone', 'Show the retry')]
    return Effect.gen(function* () {
      const task = yield* taskOf([
        ['api', api],
        ['phone', phone],
      ])
      const message = yield* turn(task, 'person')
      assert.match(
        yield* callTool(task.lead, 'merge_pull_request', { message }),
        /^Kept: your task’s 2 pull requests merge one after another/,
      )
      assert.deepStrictEqual(service.merged, [])
      assert.deepStrictEqual((yield* shown(task)).says, [
        [api, null, null],
        [phone, 'sent_back', 'Not merged: PR #1 is a draft.'],
      ])
    }).pipe(Effect.provide(layer(service)))
  })
})
