import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { identify } from '@althar/testing'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { CantMerge, ChangedSinceSeen, OutwardUncertain, ShipRefused } from '../../../src/kit/errors/errors'
import { ConnectorFailed } from '@althar/connectors'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { callTool, fakeConnectors, HOST, hosted, items, runtime, settle, until } from '../../support/support'

/*
 * A pull request merges only into the branch its work is to go into, at a head the person saw, and once: one stacked on
 * another never into that one's branch once it merged or closed, whatever kept it from being pointed on; and a merge whose
 * answer was lost, or that never landed, can be pressed again.
 */

const runtimeWith = (github: FakeService) =>
  Queries.layer.pipe(
    Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })),
  )

const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd }).toString().trim()

const squashMerge = (bare: string, branch: string) => {
  const clone = mkdtempSync(join(tmpdir(), 'althar-merge-'))
  execFileSync('git', ['clone', '-q', bare, clone])
  const as = ['-c', 'user.name=Host', '-c', 'user.email=host@althar.test']
  git(clone, ...as, 'merge', '-q', '--squash', `origin/${branch}`)
  git(clone, ...as, 'commit', '-q', '-m', `Squashed ${branch}`)
  git(clone, 'push', '-q', 'origin', 'main')
}

const onGitHub = () => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare, webUrl: HOST })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  return { working, bare, github }
}

const cards = (projectId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const snapshot = yield* Effect.orDie(queries.coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

/** A planned task whose lead did its part and whose draft pull request opened, with no review, or reviewed as `markers` say. */
const opened = (working: string, markers = '[coordinator:plan-no-review]') =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const projects = yield* Projects
    const coordinator = yield* Coordinator
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const threadId = yield* coordinator.thread(project.projectId)
    const body = `Add a retry. [coordinator:plan] ${markers} [lead:finish] [lead:edit]`
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
    const [ready] = yield* until(cards(project.projectId), (all) => all[0]?.phase === 'ready' && all[0].change !== null)
    const card = ready ?? assert.fail('no card')
    yield* until(
      Effect.flatMap(Sessions, (sessions) => sessions.busy(card.threadId)),
      (busy) => !busy,
    )
    const sql = yield* SqlClient.SqlClient
    const [lead] = yield* sql<{ id: string }>`
      SELECT id FROM provider_sessions WHERE thread_id = ${card.threadId} ORDER BY started_at DESC LIMIT 1`
    const [first] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${card.taskId}`
    return {
      projectId: project.projectId,
      taskId: card.taskId,
      threadId: card.threadId,
      path: first?.path ?? '',
      lead: {
        role: 'lead' as const,
        projectId: project.projectId,
        threadId: card.threadId,
        sessionId: lead?.id ?? '',
        taskId: card.taskId,
      },
    }
  })

const foldersOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ id: string; name: string | null; branch: string; path: string; toward: string | null; state: string }>`
      SELECT id, name, branch, path, toward, state FROM folders WHERE task_id = ${taskId} ORDER BY created_at, rowid`
  })

/** The words of the lines on a thread. */
const noticesOf = (threadId: string) =>
  Effect.map(items(threadId), (all) => all.flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : [])))

/** A task whose first change has its pull request, with a change stacked on it whose own pull request Ship opened, into its branch. */
const stacked = (working: string, github: FakeService) =>
  Effect.gen(function* () {
    const task = yield* opened(working)
    yield* callTool(task.lead, 'start_change', { name: 'Lane heights', on: 'althar/add-a-retry' })
    const [, above] = yield* foldersOf(task.taskId)
    const path = above?.path ?? ''
    writeFileSync(join(path, 'lanes.txt'), 'taller\n')
    git(path, 'add', 'lanes.txt')
    git(path, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-m', 'Taller lanes')
    yield* (yield* Runs).ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
    yield* until(
      Effect.sync(() => github.changes.length),
      (count) => count === 2,
    )
    // Both are read again once they are open, and what is read then is what the person sees.
    yield* settle()
    return { ...task, above: path, url: github.changes[1]?.url ?? '' }
  })

const stateOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${taskId}`
    return task?.state
  })

const headOf = (github: FakeService, number: number) => github.changes[number - 1]?.headSha ?? ''
const mergedOn = (github: FakeService) => github.merged.map((one) => one.number)

/** What Althar last heard of a pull request, once it is as `heard` says. */
const heard = (
  taskId: string,
  number: number,
  is: (seen: { readonly state: string; readonly target: string; readonly listening: number }) => boolean,
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* (yield* Changes).refresh(taskId)
    yield* until(
      sql<{ state: string; target: string; listening: number }>`
        SELECT state, json_extract(snapshot, '$.target') AS target, listening FROM external_links
        WHERE task_id = ${taskId} AND kind = 'change' AND json_extract(snapshot, '$.number') = ${number}`,
      (rows) => rows[0] !== undefined && is(rows[0]),
    )
  })

/** As long passed since each action was asked for as a merge is waited for. */
const later = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  yield* sql`UPDATE mutation_receipts SET created_at = '2026-01-01T00:00:00.000Z'`
})

describe('where a stacked pull request merges', () => {
  const astray = (error: unknown) =>
    error instanceof CantMerge ? [error.why, error.change, error.detail, error.into] : assert.fail(String(error))

  it.live('isn’t the branch of the one beneath it once that merged, where its host won’t point it on', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* stacked(working, github)
      github.failNext('editChange', 'forbidden')
      const refused = yield* Effect.flip((yield* Changes).merge(task.taskId, headOf(github, 2), task.url))
      assert.deepStrictEqual(astray(refused), ['astray', 'PR #2', 'althar/add-a-retry', 'main'])
      assert.deepStrictEqual(mergedOn(github), [1])
      assert.strictEqual(yield* stateOf(task.taskId), 'open')
      // Pointed on by hand, the person looks again, and it merges.
      github.editByHand(2, { target: 'main' })
      yield* heard(task.taskId, 2, (seen) => seen.target === 'main')
      yield* (yield* Changes).merge(task.taskId, headOf(github, 2), task.url)
      assert.deepStrictEqual(mergedOn(github), [1, 2])
      yield* until(stateOf(task.taskId), (state) => state === 'done')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('isn’t that branch where it is listened to no more', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* stacked(working, github)
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE external_links SET listening = 0 WHERE url = ${task.url}`
      const refused = yield* Effect.flip((yield* Changes).merge(task.taskId, headOf(github, 2), task.url))
      assert.deepStrictEqual(astray(refused), ['astray', 'PR #2', 'althar/add-a-retry', 'main'])
      assert.deepStrictEqual(mergedOn(github), [1])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('isn’t that branch where the one beneath it closed unmerged', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* stacked(working, github)
      const repository = yield* github.repository(['meridian', 'api'])
      yield* github.closeChange(repository, yield* github.change(repository, 1))
      yield* heard(task.taskId, 1, (seen) => seen.state === 'closed')
      const refused = yield* Effect.flip((yield* Changes).merge(task.taskId, headOf(github, 2), task.url))
      assert.deepStrictEqual(astray(refused), ['astray', 'PR #2', 'althar/add-a-retry', 'main'])
      assert.deepStrictEqual(mergedOn(github), [])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('is read again where its host has it going elsewhere than the person saw', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      github.editByHand(1, { target: 'release' })
      const url = github.changes[0]?.url ?? ''
      const merge = Effect.flatMap(Changes, (changes) => changes.merge(task.taskId, headOf(github, 1), url))
      assert.instanceOf(yield* Effect.flip(merge), ChangedSinceSeen)
      assert.deepStrictEqual(mergedOn(github), [])
      // Seen there, it is the person's own choice.
      yield* merge
      assert.deepStrictEqual(mergedOn(github), [1])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('leaves its task open where it went into a branch merged already, and not where it went in first', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* stacked(working, github)
      const sql = yield* SqlClient.SqlClient
      github.failNext('editChange', 'forbidden')
      squashMerge(bare, 'althar/add-a-retry')
      github.mergeByHand(1)
      yield* heard(task.taskId, 1, (seen) => seen.state === 'merged' && seen.listening === 0)
      github.mergeByHand(2)
      yield* heard(task.taskId, 2, (seen) => seen.state === 'merged' && seen.listening === 0)
      assert.strictEqual(yield* stateOf(task.taskId), 'open')
      assert.include(yield* noticesOf(task.threadId), 'Not done yet: PR #2 went into althar/add-a-retry, not main.')
      // Heard the other way round, it went in with the one beneath it.
      yield* sql`UPDATE thread_items SET content = json_set(content, '$.url', ${`${task.url}?`})
        WHERE json_extract(content, '$.kind') = 'merged' AND json_extract(content, '$.url') = ${task.url}`
      yield* sql`UPDATE thread_items SET content = json_set(content, '$.url', ${task.url}) WHERE rowid = (SELECT min(rowid) FROM thread_items
        WHERE thread_id = ${task.threadId})`
      yield* sql`UPDATE thread_items SET content = json_set(content, '$.kind', 'merged') WHERE rowid = (SELECT min(rowid) FROM thread_items
        WHERE thread_id = ${task.threadId})`
      yield* sql`UPDATE external_links SET listening = 1 WHERE url = ${task.url}`
      yield* (yield* Changes).refresh(task.taskId)
      yield* until(stateOf(task.taskId), (state) => state === 'done')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('is found again after a stop, or a host that couldn’t be asked, came before it was pointed on', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* stacked(working, github)
      const sql = yield* SqlClient.SqlClient
      const url = github.changes[0]?.url ?? ''
      github.failNext('editChange', 'unreachable')
      yield* (yield* Changes).merge(task.taskId, headOf(github, 1), url)
      const listening = sql<{ listening: number }>`SELECT listening FROM external_links WHERE url = ${url}`
      assert.deepStrictEqual(yield* listening, [{ listening: 1 }])
      assert.strictEqual(github.changes[1]?.target, 'althar/add-a-retry')
      yield* heard(task.taskId, 1, (seen) => seen.listening === 0)
      assert.strictEqual(github.changes[1]?.target, 'main')
      const said = (yield* noticesOf(task.threadId)).filter((line) => line.includes('goes into main now'))
      assert.deepStrictEqual(said, ['PR #2 goes into main now, as PR #1 merged.'])
      assert.isFalse((yield* noticesOf(task.threadId)).some((line) => line.includes('point it at')))
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('the head a merge is for', () => {
  it.live('is the one the person saw for each beneath it too, and none of them merges without its commits held for Ship', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* stacked(working, github)
      const sql = yield* SqlClient.SqlClient
      const merge = Effect.flatMap(Changes, (changes) => changes.merge(task.taskId, headOf(github, 2), task.url))
      github.pushByHand(1)
      assert.instanceOf(yield* Effect.flip(merge), ChangedSinceSeen)
      assert.deepStrictEqual(mergedOn(github), [])
      writeFileSync(join(task.path, 'more.txt'), 'more\n')
      git(task.path, 'add', 'more.txt')
      git(task.path, 'commit', '-q', '-m', 'More')
      yield* sql`UPDATE folders SET held_at = '2026-10-01T09:00:00.000Z' WHERE task_id = ${task.taskId} AND path = ${task.path}`
      const refused = yield* Effect.flip(merge)
      assert.strictEqual(refused instanceof ShipRefused ? refused.why : '', 'held')
      assert.deepStrictEqual(mergedOn(github), [])
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a merge asked for again', () => {
  const merging = (working: string, github: FakeService) =>
    Effect.gen(function* () {
      const task = yield* opened(working)
      const changes = yield* Changes
      return { ...task, merge: changes.merge(task.taskId, headOf(github, 1), github.changes[0]?.url) }
    })

  it.live('goes to its host at once where the last never got there', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const { merge } = yield* merging(working, github)
      github.failNext('merge', 'unreachable', undefined, undefined, { undone: true })
      assert.instanceOf(yield* Effect.flip(merge), ConnectorFailed)
      yield* merge
      assert.deepStrictEqual(mergedOn(github), [1])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('waits a while where the last one’s answer was lost, then goes again', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const { merge, taskId } = yield* merging(working, github)
      github.failNext('merge', 'unreachable')
      assert.instanceOf(yield* Effect.flip(merge), ConnectorFailed)
      assert.instanceOf(yield* Effect.flip(merge), OutwardUncertain)
      yield* later
      yield* merge
      assert.deepStrictEqual(mergedOn(github), [1])
      yield* until(stateOf(taskId), (state) => state === 'done')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('goes again where its host took the last and it hasn’t landed in a while', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const { merge, taskId } = yield* merging(working, github)
      github.landLater()
      yield* merge
      yield* merge
      assert.deepStrictEqual(mergedOn(github), [1])
      yield* later
      yield* merge
      assert.deepStrictEqual(mergedOn(github), [1, 1])
      github.mergeByHand(1)
      yield* until(stateOf(taskId), (state) => state === 'done')
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})
