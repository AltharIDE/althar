import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

import { CANVASES_FOLDER } from '@althar/contracts'
import { makeFakeService } from '@althar/connectors/testing'
import { identify } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Fiber, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { CanvasSaves } from '../../../src/coordinator/canvases/canvasSaves'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { RuntimeConfig } from '../../../src/store/instance/config'
import { Queries } from '../../../src/read/queries/queries'
import { Sessions } from '../../../src/sessions/sessions'
import { whileCopyHolds } from '../../../src/workspace/worktrees/coordinatorFolder'
import * as Runtime from '../../../src/runtime'
import { callTool, fakeConnectors, HOST, hosted, runtime, settle, until } from '../../support/support'
import { ask, cards, connect, git, pushByHand, tipOf } from '../../support/changesSupport'

/*
 * The coordinator's copies of the project's repositories are made fresh as each of its turns ends, so the next goes out at
 * once; a merge or a push Althar makes or hears of after that makes them fresh again, at once where no turn reads them,
 * so it never reads the host from before it (DEV-324). Where the host doesn't answer, its turn says the copy may be out of
 * date. The copy is read as each prompt reaches the agent: what its turn reads, before its end makes it fresh again.
 */

const BRANCH = 'althar/add-a-retry'

/** A merge on the host of the task's branch into main, as its button makes one: the merge commit. */
const mergeOnHost = (bare: string) => {
  const before = git(bare, 'rev-parse', 'main')
  const branch = git(bare, 'rev-parse', BRANCH)
  const tree = git(bare, 'merge-tree', '--write-tree', before, branch)
  const by = ['-c', 'user.name=Dana', '-c', 'user.email=dana@example.test']
  const merged = git(bare, ...by, 'commit-tree', '-p', before, '-p', branch, '-m', 'Merge pull request #1', tree)
  git(bare, 'update-ref', 'refs/heads/main', merged)
  return merged
}

/**
 * A task whose pull request is open on the host, with pushes the person's, so its lead's commits wait for their press;
 * the person's git reaching the host's repository, as it would GitHub, and Althar's own sign-in reaching it too unless
 * `reach.signed` says not; and its coordinator, whose copy is read as each of its prompts reaches the agent: its prompt,
 * its commit, and the host's branches as its remote lists them.
 */
const opened = () => {
  const { working, bare } = hosted()
  const reach = { signed: true }
  const github = makeFakeService({ pushUrl: () => (reach.signed ? bare : join(bare, 'gone')), headOf: tipOf(bare) })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  const at: { copy: string | null } = { copy: null }
  const seen: Array<{
    readonly asked: string
    readonly prompt: string
    readonly head: string
    readonly listed: ReadonlyMap<string, string>
  }> = []
  const promptAsked = (prompt: string) => {
    if (at.copy === null) return
    const copy = at.copy
    const run = (...args: Array<string>) => execFileSync('git', args, { cwd: copy, encoding: 'utf8' }).trim()
    const listed = run('ls-remote', '--heads', 'origin')
      .split('\n')
      .map((line) => line.split('\t'))
      .map(([sha = '', ref = '']) => [ref.replace(/^refs\/heads\//, ''), sha] as const)
    seen.push({ asked: prompt.split('\n').at(-1) ?? '', prompt, head: run('rev-parse', 'HEAD'), listed: new Map(listed) })
  }
  const layer = Queries.layer.pipe(
    Layer.provideMerge(runtime(':memory:', { promptAsked }, { connectors: fakeConnectors({ github }), listenEvery: Duration.millis(100) })),
  )
  /** The person's git reaching the host, or not, as with no SSH agent the app can use. */
  const personReaches = (reaches: boolean) =>
    reaches
      ? git(working, 'config', `url.${bare}.insteadOf`, `${HOST}/meridian/api.git`)
      : git(working, 'config', '--unset', `url.${bare}.insteadOf`)
  const ready = Effect.gen(function* () {
    yield* connect('github', HOST)
    const projectId = yield* ask(
      working,
      'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]',
      pushByHand,
    )
    const [card] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0]?.change != null)
    const sql = yield* SqlClient.SqlClient
    const [where] = yield* sql<{ project: string; repository: string; repositoryId: string; worktree: string; threadId: string }>`
      SELECT p.slug AS project, b.slug AS repository, b.id AS repository_id, w.path AS worktree, t.id AS thread_id FROM projects p
      JOIN repository_bindings b ON b.project_id = p.id JOIN workspaces w ON w.binding_id = b.id
      JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
      WHERE p.id = ${projectId}`
    const projectFolder = join((yield* RuntimeConfig).worktreeRoot, where?.project ?? '')
    const copy = join(projectFolder, '.coordinator', where?.repository ?? '')
    // When Althar last fetched all of the host's branches for it, kept beside its mirror.
    const stamp = join(projectFolder, '.coordinator-mirrors', `${where?.repository ?? ''}.fetched`)
    at.copy = copy
    personReaches(true)
    const coordinator = yield* Coordinator
    const threadId = yield* coordinator.thread(projectId)
    const turns = sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`
    /** Asks the coordinator, and waits for its turn: its prompt read, its end made its copies fresh. Its copy as the turn read it. */
    const asked = (body: string) =>
      Effect.gen(function* () {
        const before = (yield* turns).length
        yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
        yield* until(turns, (all) => all.length > before && all.every((one) => one.state === 'completed'))
        yield* settle()
        const [read] = seen.filter((one) => one.asked === body)
        assert.isDefined(read, 'the copy was read as its prompt reached the agent')
        return read!
      })
    // A turn whose end makes its copies fresh, now that the person's git reaches the host.
    yield* asked('Hello.')
    return {
      projectId,
      taskId: card?.taskId ?? '',
      threadId: where?.threadId ?? '',
      repositoryId: where?.repositoryId ?? '',
      here: where?.worktree ?? '',
      copy,
      stamp,
      asked,
    }
  })
  return { working, bare, github, reach, layer, personReaches, ready }
}

describe("the coordinator's copies", () => {
  it.live('read a merge Althar heard of at once, made fresh before its next turn, as their remote lists it too', () => {
    const { bare, github, layer, ready } = opened()
    return Effect.gen(function* () {
      const { projectId, copy, asked } = yield* ready
      // A turn whose end made its copies fresh, from the host's main as it was before the merge.
      const before = git(bare, 'rev-parse', 'main')
      assert.strictEqual((yield* asked('Where does the retry stand?')).head, before)

      // The pull request merges on the host, and Althar hears it: the task settles, and with no turn of the coordinator's
      // reading them, its copies are made fresh at once, in the background.
      const merged = mergeOnHost(bare)
      github.mergeByHand(1)
      yield* until(cards(projectId), (all) => all[0]?.phase === 'settled')
      yield* settle()
      assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), merged)

      // Its next turn reads the merge, never the main of before, and isn't told the copy may be out of date.
      const now = yield* asked('Is the retry on main now?')
      assert.deepStrictEqual({ head: now.head, listed: now.listed.get('main') }, { head: merged, listed: merged })
      assert.notInclude(now.prompt, 'may be out of date')
    }).pipe(Effect.provide(layer))
  })

  it.live('read a push Althar made at its very next turn, as their remote lists it', () => {
    const { bare, layer, ready } = opened()
    return Effect.gen(function* () {
      const changes = yield* Changes
      const { projectId, taskId, here, asked } = yield* ready
      assert.strictEqual((yield* asked('Where does the retry stand?')).listed.get(BRANCH), git(bare, 'rev-parse', BRANCH))

      // The lead commits, and the person pushes it.
      git(here, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '--allow-empty', '-m', 'Retry twice')
      const [seen] = yield* until(cards(projectId), (all) => all[0]?.change?.unpushed === 1)
      yield* changes.push(taskId, seen?.change?.localHead ?? '')
      const pushed = git(bare, 'rev-parse', BRANCH)
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), 'Retry twice')

      assert.strictEqual((yield* asked('Did the retry go up?')).listed.get(BRANCH), pushed)
    }).pipe(Effect.provide(layer))
  })

  it.live('read a canvas saved to main from the window at the next turn, however soon after its last', () => {
    const { bare, layer, ready } = opened()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, taskId, threadId, repositoryId, here, asked } = yield* ready
      yield* asked('Where does the retry stand?')

      // The lead draws a canvas and publishes it; the person saves it to main from the window.
      const file = join(here, CANVASES_FOLDER, 'sign-in', 'index.md')
      mkdirSync(dirname(file), { recursive: true })
      writeFileSync(file, '# Sign in\n')
      const lead = { role: 'lead' as const, projectId, threadId, sessionId: 'session', taskId }
      assert.include(yield* callTool(lead, 'canvas_publish', { name: 'sign-in' }), 'Published sign-in v1')
      const [canvas] = yield* sql<{ id: string }>`SELECT id FROM canvases WHERE project_id = ${projectId}`
      const canvasId = canvas?.id ?? assert.fail('No canvas')
      yield* (yield* CanvasSaves).save({ canvasId, repositoryId, path: 'designs/sign-in', how: 'main', follow: false })
      yield* until(sql<{ state: string }>`SELECT state FROM canvas_saves WHERE canvas_id = ${canvasId}`, ([row]) => row?.state === 'saved')
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', 'main'), 'Save Sign in v1 from Althar')

      const now = yield* asked('Is the sign-in canvas on main?')
      assert.deepStrictEqual(
        { head: now.head, listed: now.listed.get('main') },
        { head: git(bare, 'rev-parse', 'main'), listed: git(bare, 'rev-parse', 'main') },
      )
    }).pipe(Effect.provide(layer))
  })

  it.live('fetch main with Althar’s own sign-in where the person’s git can’t reach the host, and say the rest may be old', () => {
    const { bare, github, layer, personReaches, ready } = opened()
    return Effect.gen(function* () {
      const { projectId, asked } = yield* ready
      yield* asked('Where does the retry stand?')

      // The person's git reaches the host no more; the pull request merges there, and Althar hears it.
      personReaches(false)
      const merged = mergeOnHost(bare)
      github.mergeByHand(1)
      yield* until(cards(projectId), (all) => all[0]?.phase === 'settled')

      const now = yield* asked('Is the retry on main now?')
      assert.deepStrictEqual({ head: now.head, listed: now.listed.get('main') }, { head: merged, listed: merged })
      assert.include(now.prompt, "host didn't answer the person's git as its copy was made")
      assert.include(now.prompt, "fetched with Althar's own sign-in")
      assert.include(now.prompt, 'may be out of date')
    }).pipe(Effect.provide(layer))
  })

  it.live('tell its turn where the host didn’t answer at all: the copy may be out of date, as of Althar’s last fetch', () => {
    const { bare, github, reach, layer, personReaches, ready } = opened()
    return Effect.gen(function* () {
      const { projectId, stamp, asked } = yield* ready
      const before = git(bare, 'rev-parse', 'main')
      assert.notInclude((yield* asked('Where does the retry stand?')).prompt, 'may be out of date')
      const last = readFileSync(stamp, 'utf8')

      // Neither the person's git nor Althar's sign-in reaches the host; the pull request merges there all the same.
      personReaches(false)
      reach.signed = false
      mergeOnHost(bare)
      github.mergeByHand(1)
      yield* until(cards(projectId), (all) => all[0]?.phase === 'settled')

      const now = yield* asked('Is the retry on main now?')
      assert.strictEqual(now.head, before)
      assert.include(now.prompt, "host didn't answer as its copy was made")
      assert.include(now.prompt, 'as Althar last fetched them, on ')
      assert.include(now.prompt, 'may be out of date')
      // Nothing fetched since, so it says when it last did.
      assert.strictEqual(readFileSync(stamp, 'utf8'), last)
      // Told once: the next turn, the host still silent, isn't told again.
      assert.notInclude((yield* asked('And now?')).prompt, 'may be out of date')
    }).pipe(Effect.provide(layer))
  })

  it.live('are made again where the host moved while they were made, rather than kept from before it', () => {
    const { bare, layer, ready } = opened()
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const { projectId, copy, stamp, asked } = yield* ready
      const before = git(bare, 'rev-parse', 'main')
      yield* asked('Where does the retry stand?')

      // A read of the copy holds it: a refresh fetches, then waits for it to check out.
      const held = yield* Deferred.make<void>()
      const release = yield* Deferred.make<void>()
      const reading = yield* Effect.forkChild(
        whileCopyHolds(copy, Effect.andThen(Deferred.succeed(held, undefined), Deferred.await(release))),
      )
      yield* Deferred.await(held)
      const was = readFileSync(stamp, 'utf8')
      // A push Althar made: with no turn reading them, the copies are made fresh now, and fetch the host as it is.
      yield* sessions.hostMoved(projectId)
      yield* until(
        Effect.sync(() => readFileSync(stamp, 'utf8')),
        (now) => now !== was,
      )
      // The host moves again before that refresh is over, and Althar hears it.
      const merged = mergeOnHost(bare)
      assert.notStrictEqual(merged, before)
      yield* sessions.hostMoved(projectId)
      yield* Deferred.succeed(release, undefined)
      yield* Fiber.join(reading)
      yield* settle()

      // Made once more: the fetch it made was from before the merge.
      assert.strictEqual(git(copy, 'rev-parse', 'HEAD'), merged)
      assert.strictEqual((yield* asked('Is the retry on main now?')).listed.get('main'), merged)
    }).pipe(Effect.provide(layer))
  })
})
