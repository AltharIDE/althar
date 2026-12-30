import { execFileSync } from 'node:child_process'
import { appendFileSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { MergeRules } from '@althar/connectors'
import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ShipRoute } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { ShipRefused } from '../../../src/kit/errors/errors'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { callTool, fakeConnectors, HOST, hosted, notices, runtime, until } from '../../support/support'
import { identify } from '@althar/testing'

/*
 * What a Ship may say went up, and what it merges, where a task has several
 * changes or its published commits were rewritten: nothing is said shipped
 * that stayed here, nothing merges on checks no one read, and what the person
 * pressed Ship on is what goes.
 */

const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd }).toString().trim()

const BRANCH = 'althar/add-a-retry'

const onGitHub = (...checks: ReadonlyArray<string>) => {
  const { working, bare } = hosted()
  const github: FakeService = makeFakeService({
    pushUrl: () => bare,
    // A pull request is at what its branch has on the host.
    headOf: (number) => {
      const source = github.changes[number - 1]?.source
      return source === undefined ? null : git(bare, 'rev-parse', source)
    },
    rulesOf: (): MergeRules => ({ requiredChecks: checks, needs: [] }),
  })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  return { working, bare, github }
}

const withHost = (github: FakeService, filename = ':memory:') =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        filename,
        {},
        { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1), externalWaitEvery: Duration.millis(100) },
      ),
    ),
  )

const foldersOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ id: string; name: string | null; path: string; held: string | null }>`
      SELECT id, name, path, held_at AS held FROM folders WHERE task_id = ${taskId} ORDER BY created_at, rowid`
  })

/** A planned task with no reviewer, whose lead did its part and whose draft pull request opened. */
const opened = (working: string) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const coordinator = yield* Coordinator
    const threadId = yield* coordinator.thread(project.projectId)
    const body = 'Add a retry. [coordinator:plan] [coordinator:plan-no-review] [lead:finish] [lead:edit]'
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
    const [card] = yield* until(
      Effect.map(
        Effect.flatMap(Queries, (queries) => Effect.orDie(queries.coordinator(project.projectId))),
        (seen) => seen.items.flatMap((item) => (item.kind === 'task' ? [item.content] : [])),
      ),
      (all) => all[0]?.phase === 'ready' && all[0].change !== null,
    )
    if (card === undefined) return assert.fail('no card')
    yield* until(
      Effect.flatMap(Sessions, (sessions) => sessions.busy(card.threadId)),
      (busy) => !busy,
    )
    const sql = yield* SqlClient.SqlClient
    const [lead] = yield* sql<{ id: string }>`
      SELECT id FROM provider_sessions WHERE thread_id = ${card.threadId} ORDER BY started_at DESC LIMIT 1`
    const [first] = yield* foldersOf(card.taskId)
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

type Task = Effect.Success<ReturnType<typeof opened>>

/** Another change of the task's, stacked on one's branch where `on` names it: its folder here. */
const another = (task: Task, name: string, on?: string) =>
  Effect.gen(function* () {
    yield* callTool(task.lead, 'start_change', { name, ...(on === undefined ? {} : { on }) })
    return (yield* foldersOf(task.taskId)).find((one) => one.name === name) ?? assert.fail(`no ${name}`)
  })

const AS = ['-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test']

const commitIn = (path: string, file: string, message: string) => {
  appendFileSync(join(path, file), `${message}\n`)
  git(path, 'add', '-A')
  git(path, ...AS, 'commit', '-q', '-m', message)
  return git(path, 'rev-parse', 'HEAD')
}

/** The task's work waits for Ship, as the person's turns leave it. */
const held = (taskId: string) =>
  Effect.flatMap(SqlClient.SqlClient, (sql) => sql`UPDATE folders SET held_at = ${new Date().toISOString()} WHERE task_id = ${taskId}`)

/** Ship, pressed once nothing of the task is at work. */
const ship = (taskId: string, route: ShipRoute) =>
  until(
    Effect.gen(function* () {
      const pressed = (yield* Runs).ship({ envelope: yield* Runtime.envelope('task.ship', { taskId }), taskId, route })
      return yield* pressed.pipe(
        Effect.as(true),
        Effect.catch((refused) =>
          refused instanceof ShipRefused && refused.why === 'working' ? Effect.succeed(false) : Effect.fail(refused),
        ),
      )
    }),
    (pressed) => pressed,
  )

const ships = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ id: string; state: string }>`
      SELECT id, state FROM runs WHERE task_id = ${taskId} AND json_type(parameters, '$.ships') = 'object' ORDER BY created_at, rowid`
  })

const shipped = (taskId: string, count: number) =>
  until(ships(taskId), (all) => all.length === count && all.every((run) => run.state === 'succeeded'))

const titles = (threadId: string) => Effect.map(notices(threadId), (all) => all.map((one) => String(one['title'] ?? '')))

/** Why its Ship needs the person, in the words of what refused it. */
const stuck = (threadId: string) =>
  Effect.gen(function* () {
    const seen = yield* (yield* Queries).thread(threadId)
    return seen.attention.flatMap((one) => (one.stuck?.step === 'publish' ? [one.stuck.detail] : []))
  })

describe('a Ship of what a rewritten branch has', () => {
  it.live('stops, keeping its hold and merging nothing, until the person replaces what was published', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const published = git(bare, 'rev-parse', BRANCH)
      git(task.path, ...AS, 'commit', '-q', '--amend', '-m', 'Add a retry, said better')
      yield* held(task.taskId)
      yield* ship(task.taskId, { review: false, far: 'merge' })
      const [why] = yield* until(stuck(task.threadId), (all) => all.length > 0)
      assert.strictEqual(
        why,
        'Nothing went up: PR #1 has commits this branch no longer does, as after an amend or a rebase. Replace them from its card, or have the lead bring them in, then ship again.',
      )
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), published)
      assert.isNotNull((yield* foldersOf(task.taskId))[0]?.held)
      assert.lengthOf(github.merged, 0)
    }).pipe(Effect.provide(withHost(github)))
  })

  it.live('Merge now stops too, and merges nothing', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const published = git(bare, 'rev-parse', BRANCH)
      git(task.path, ...AS, 'commit', '-q', '--amend', '-m', 'Add a retry, said better')
      yield* held(task.taskId)
      const refused = yield* Effect.flip(
        (yield* Runs).mergeWaiting({
          envelope: yield* Runtime.envelope('task.merge', { taskId: task.taskId, how: 'now' }),
          taskId: task.taskId,
          how: 'now',
          head: published,
        }),
      )
      assert.include(String((refused as { message?: string }).message), 'Nothing went up: PR #1 has commits')
      assert.isNotNull((yield* foldersOf(task.taskId))[0]?.held)
      assert.lengthOf(github.merged, 0)
    }).pipe(Effect.provide(withHost(github)))
  })

  it.live('stops where the task doesn’t follow its pull request any more', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      const published = git(bare, 'rev-parse', BRANCH)
      commitIn(task.path, 'retry.txt', 'Retry twice')
      yield* held(task.taskId)
      yield* sql`UPDATE external_links SET listening = 0 WHERE task_id = ${task.taskId}`
      yield* ship(task.taskId, { review: false, far: 'push' })
      const [why] = yield* until(stuck(task.threadId), (all) => all.length > 0)
      assert.strictEqual(why, 'Nothing went up: the task doesn’t follow PR #1 any more. Attach it again, then ship again.')
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), published)
      assert.isNotNull((yield* foldersOf(task.taskId))[0]?.held)
    }).pipe(Effect.provide(withHost(github)))
  })
})

describe('a Ship of several changes', () => {
  it.live('merges a stack only once the one beneath passes its own checks', () => {
    const { working, github } = onGitHub('test')
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const above = yield* another(task, 'Lane heights', BRANCH)
      commitIn(above.path, 'lanes.txt', 'Taller lanes')
      yield* ship(task.taskId, { review: false, far: 'push' })
      yield* shipped(task.taskId, 1)
      github.setChecks(1, [{ name: 'test', state: 'running' }])
      github.setChecks(2, [{ name: 'test', state: 'passed' }])
      commitIn(above.path, 'lanes.txt', 'Taller still')
      yield* ship(task.taskId, { review: false, far: 'merge' })
      yield* until(titles(task.threadId), (all) => all.some((one) => one.startsWith('PR #1 merges once test passes')))
      assert.lengthOf(github.merged, 0)
      github.setChecks(1, [{ name: 'test', state: 'passed' }])
      yield* shipped(task.taskId, 2)
      assert.deepStrictEqual(
        github.merged.map((one) => one.number),
        [1, 2],
      )
    }).pipe(Effect.provide(withHost(github)))
  })

  it.live('merges none of a stack whose bottom someone else pushed to since the person pressed', () => {
    const { working, bare, github } = onGitHub('test')
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const above = yield* another(task, 'Lane heights', BRANCH)
      commitIn(above.path, 'lanes.txt', 'Taller lanes')
      yield* ship(task.taskId, { review: false, far: 'push' })
      yield* shipped(task.taskId, 1)
      // Pushed as Althar isn't looking, and heard before its merge stop reads it.
      const clone = mkdtempSync(join(tmpdir(), 'althar-other-'))
      execFileSync('git', ['clone', '-q', '-b', BRANCH, bare, clone])
      commitIn(clone, 'theirs.txt', 'From elsewhere')
      github.setChecks(1, [{ name: 'test', state: 'passed' }])
      github.setChecks(2, [{ name: 'test', state: 'passed' }])
      const sql = yield* SqlClient.SqlClient
      const [seen] = yield* sql<{ url: string }>`SELECT url FROM external_links WHERE url = ${github.changes[0]?.url ?? ''}`
      commitIn(above.path, 'lanes.txt', 'Taller still')
      yield* sql`CREATE TRIGGER theirs AFTER INSERT ON runs BEGIN
        UPDATE external_links SET snapshot = json_set(snapshot, '$.headSha', '${sql.literal(git(clone, 'rev-parse', 'HEAD'))}')
          WHERE url = '${sql.literal(seen?.url ?? '')}'; END`
      git(clone, 'push', '-q', 'origin', BRANCH)
      yield* ship(task.taskId, { review: false, far: 'merge' })
      yield* shipped(task.taskId, 2)
      assert.lengthOf(github.merged, 0)
      assert.isTrue((yield* titles(task.threadId)).some((one) => one.startsWith('Shipped, but not merged: ')))
    }).pipe(Effect.provide(withHost(github)))
  })

  it.live('merges none of a stack whose bottom fails its checks, and says which', () => {
    const { working, github } = onGitHub('test')
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const above = yield* another(task, 'Lane heights', BRANCH)
      commitIn(above.path, 'lanes.txt', 'Taller lanes')
      github.setChecks(1, [{ name: 'test', state: 'failed' }])
      yield* ship(task.taskId, { review: false, far: 'push' })
      yield* shipped(task.taskId, 1)
      github.setChecks(2, [{ name: 'test', state: 'passed' }])
      commitIn(above.path, 'lanes.txt', 'Taller still')
      yield* ship(task.taskId, { review: false, far: 'merge' })
      yield* shipped(task.taskId, 2)
      assert.lengthOf(github.merged, 0)
      assert.isTrue((yield* titles(task.threadId)).some((one) => one.startsWith('Not merged: test failed on PR #1')))
    }).pipe(Effect.provide(withHost(github)))
  })

  it.live('sends each at what it was as the person pressed: what came after waits, held', () => {
    const { working, bare, github } = onGitHub('test')
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const lanes = yield* another(task, 'Lane heights')
      commitIn(lanes.path, 'lanes.txt', 'Taller lanes')
      commitIn(task.path, 'retry.txt', 'Retry twice')
      yield* held(task.taskId)
      github.setChecks(1, [{ name: 'test', state: 'running' }])
      // The first waits at its merge stop as the second goes on being worked on.
      yield* ship(task.taskId, { review: false, far: 'merge' })
      yield* until(titles(task.threadId), (all) => all.some((one) => one.startsWith('PR #1 merges once test passes')))
      commitIn(lanes.path, 'lanes.txt', 'Taller still')
      github.setChecks(1, [{ name: 'test', state: 'passed' }])
      github.setChecks(2, [{ name: 'test', state: 'passed' }])
      yield* shipped(task.taskId, 2)
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', 'althar/lane-heights'), 'Taller lanes')
      const after = yield* foldersOf(task.taskId)
      assert.isNull(after[0]?.held)
      assert.isNotNull(after[1]?.held)
    }).pipe(Effect.provide(withHost(github)))
  })

  it.live('takes up at the launch the changes still to ship as Althar stopped', () => {
    const { working, bare, github } = onGitHub()
    const filename = join(mkdtempSync(join(tmpdir(), 'althar-ships-')), 'althar.db')
    return Effect.gen(function* () {
      const task = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const its = yield* opened(working)
        const lanes = yield* another(its, 'Lane heights')
        commitIn(its.path, 'retry.txt', 'Retry twice')
        yield* held(its.taskId)
        yield* ship(its.taskId, { review: false, far: 'push' })
        const [run] = yield* shipped(its.taskId, 1)
        const head = commitIn(lanes.path, 'lanes.txt', 'Taller lanes')
        // As it was between the end of the first's Ship and the start of the next's.
        yield* sql`UPDATE runs SET parameters = json_set(parameters, '$.ships.next', json(${JSON.stringify([lanes.id])}),
          '$.ships.nextHeads', json(${JSON.stringify({ [lanes.id]: head })})) WHERE id = ${run?.id ?? ''}`
        return its
      }).pipe(Effect.provide(withHost(github, filename)))
      yield* Effect.gen(function* () {
        yield* shipped(task.taskId, 2)
        assert.strictEqual(git(bare, 'log', '-1', '--format=%s', 'althar/lane-heights'), 'Taller lanes')
      }).pipe(Effect.provide(withHost(github, filename)))
    })
  })

  it.live('says in the thread which it gave up, and takes them up no more', () => {
    const { working, github } = onGitHub()
    const filename = join(mkdtempSync(join(tmpdir(), 'althar-ships-')), 'althar.db')
    return Effect.gen(function* () {
      const task = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const its = yield* opened(working)
        const lanes = yield* another(its, 'Lane heights')
        commitIn(its.path, 'retry.txt', 'Retry twice')
        yield* held(its.taskId)
        yield* ship(its.taskId, { review: false, far: 'push' })
        const [run] = yield* shipped(its.taskId, 1)
        const head = commitIn(lanes.path, 'lanes.txt', 'Taller lanes')
        yield* sql`UPDATE runs SET parameters = json_set(parameters, '$.ships.next', json(${JSON.stringify([lanes.id])}),
          '$.ships.nextHeads', json(${JSON.stringify({ [lanes.id]: head })})) WHERE id = ${run?.id ?? ''}`
        // Its plan can't be read, so no Ship of it starts.
        yield* sql`UPDATE task_plans SET parameters = '{}' WHERE task_id = ${its.taskId}`
        return its
      }).pipe(Effect.provide(withHost(github, filename)))
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* until(titles(task.threadId), (all) => all.some((one) => one.startsWith('Not shipped: Lane heights. ')))
        assert.lengthOf(yield* ships(task.taskId), 1)
        const [kept] = yield* sql<{ heads: string | null }>`
          SELECT json_extract(parameters, '$.ships.nextHeads') AS heads FROM runs WHERE task_id = ${task.taskId}
          ORDER BY created_at DESC, rowid DESC LIMIT 1`
        assert.isNull(kept?.heads)
      }).pipe(Effect.provide(withHost(github, filename)))
    })
  })
})

describe('Merge now on one of several pull requests', () => {
  it.live('sends and merges that one alone: the other’s commits stay, held for Ship', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const lanes = yield* another(task, 'Lane heights')
      commitIn(lanes.path, 'lanes.txt', 'Taller lanes')
      yield* ship(task.taskId, { review: false, far: 'push' })
      yield* shipped(task.taskId, 1)
      const published = git(bare, 'rev-parse', BRANCH)
      const seen = git(bare, 'rev-parse', 'althar/lane-heights')
      commitIn(task.path, 'retry.txt', 'Retry twice')
      commitIn(lanes.path, 'lanes.txt', 'Taller still')
      yield* held(task.taskId)
      yield* (yield* Runs).mergeWaiting({
        envelope: yield* Runtime.envelope('task.merge', { taskId: task.taskId, how: 'now' }),
        taskId: task.taskId,
        how: 'now',
        url: github.changes[1]?.url ?? '',
        head: seen,
      })
      assert.deepStrictEqual(
        github.merged.map((one) => one.number),
        [2],
      )
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', 'althar/lane-heights'), 'Taller still')
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), published)
      const after = yield* foldersOf(task.taskId)
      assert.isNotNull(after[0]?.held)
      assert.isNull(after[1]?.held)
    }).pipe(Effect.provide(withHost(github)))
  })
})

describe('what only brings main in', () => {
  it.live('goes up beside another pull request with nothing waiting', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const lanes = yield* another(task, 'Lane heights')
      commitIn(lanes.path, 'lanes.txt', 'Taller lanes')
      yield* ship(task.taskId, { review: false, far: 'push' })
      yield* shipped(task.taskId, 1)
      const clone = mkdtempSync(join(tmpdir(), 'althar-main-'))
      execFileSync('git', ['clone', '-q', bare, clone])
      commitIn(clone, 'usage.ts', 'Usage card drops the time breakdown')
      git(clone, 'push', '-q', 'origin', 'main')
      git(lanes.path, 'fetch', '-q', bare, '+main:refs/remotes/origin/main')
      git(lanes.path, ...AS, 'merge', '-q', '--no-edit', 'origin/main')
      const changes = yield* Changes
      assert.isTrue(yield* changes.onlyBaseWaits(task.taskId))
      const went = yield* changes.sendBaseOnly(task.taskId)
      assert.deepStrictEqual(
        went.map((one) => one.where),
        ['PR #2'],
      )
      assert.strictEqual(git(bare, 'rev-parse', 'althar/lane-heights'), git(lanes.path, 'rev-parse', 'HEAD'))
    }).pipe(Effect.provide(withHost(github)))
  })
})
