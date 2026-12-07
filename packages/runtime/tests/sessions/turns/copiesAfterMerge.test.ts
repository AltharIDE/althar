import { execFileSync } from 'node:child_process'
import { join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import { identify } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { RuntimeConfig } from '../../../src/store/instance/config'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { fakeConnectors, HOST, hosted, runtime, settle, until } from '../../support/support'
import { ask, cards, connect, git, pushByHand, tipOf } from '../../support/changesSupport'

/*
 * The coordinator's copies of the project's repositories are made fresh as each of its turns ends, so the next goes out at
 * once; a merge or a push Althar makes or hears of after that makes them fresh again before its next turn, however soon,
 * so it never reads the host from before it (DEV-324). The copy is read as each prompt reaches the agent: what its turn
 * reads, before its end makes it fresh again.
 */

const BRANCH = 'althar/add-a-retry'

/**
 * A task whose pull request is open on the host, with pushes the person's, so its lead's commits wait for their press;
 * the person's git reaching the host's repository, as it would GitHub; and its coordinator, whose copy is read as each of
 * its prompts reaches the agent: its commit, and the host's branches as its remote lists them.
 */
const opened = () => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare) })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  const at: { copy: string | null } = { copy: null }
  const seen: Array<{ readonly asked: string; readonly head: string; readonly listed: ReadonlyMap<string, string> }> = []
  const promptAsked = (prompt: string) => {
    if (at.copy === null) return
    const copy = at.copy
    const run = (...args: Array<string>) => execFileSync('git', args, { cwd: copy, encoding: 'utf8' }).trim()
    const listed = run('ls-remote', '--heads', 'origin')
      .split('\n')
      .map((line) => line.split('\t'))
      .map(([sha = '', ref = '']) => [ref.replace(/^refs\/heads\//, ''), sha] as const)
    seen.push({ asked: prompt.split('\n').at(-1) ?? '', head: run('rev-parse', 'HEAD'), listed: new Map(listed) })
  }
  const layer = Queries.layer.pipe(
    Layer.provideMerge(runtime(':memory:', { promptAsked }, { connectors: fakeConnectors({ github }), listenEvery: Duration.millis(100) })),
  )
  const ready = Effect.gen(function* () {
    yield* connect('github', HOST)
    const projectId = yield* ask(
      working,
      'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]',
      pushByHand,
    )
    const [card] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0]?.change != null)
    const sql = yield* SqlClient.SqlClient
    const [where] = yield* sql<{ project: string; repository: string; worktree: string }>`
      SELECT p.slug AS project, b.slug AS repository, w.path AS worktree FROM projects p
      JOIN repository_bindings b ON b.project_id = p.id JOIN workspaces w ON w.binding_id = b.id
      WHERE p.id = ${projectId}`
    at.copy = join((yield* RuntimeConfig).worktreeRoot, where?.project ?? '', '.coordinator', where?.repository ?? '')
    git(working, 'config', `url.${bare}.insteadOf`, `${HOST}/meridian/api.git`)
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
    return { projectId, taskId: card?.taskId ?? '', here: where?.worktree ?? '', asked }
  })
  return { bare, github, layer, ready }
}

describe("the coordinator's copies", () => {
  it.live('read a merge Althar heard of at its very next turn, as their remote lists it too, though its last turn just ended', () => {
    const { bare, github, layer, ready } = opened()
    return Effect.gen(function* () {
      const { projectId, asked } = yield* ready
      // A turn whose end made its copies fresh, from the host's main as it was before the merge.
      const before = git(bare, 'rev-parse', 'main')
      assert.strictEqual((yield* asked('Where does the retry stand?')).head, before)

      // The pull request merges on the host, and Althar hears it: the task settles.
      const branch = git(bare, 'rev-parse', BRANCH)
      const tree = git(bare, 'merge-tree', '--write-tree', before, branch)
      const by = ['-c', 'user.name=Dana', '-c', 'user.email=dana@example.test']
      const merged = git(bare, ...by, 'commit-tree', '-p', before, '-p', branch, '-m', 'Merge pull request #1', tree)
      git(bare, 'update-ref', 'refs/heads/main', merged)
      github.mergeByHand(1)
      yield* until(cards(projectId), (all) => all[0]?.phase === 'settled')

      // Its next turn reads the merge, never the main of before.
      const now = yield* asked('Is the retry on main now?')
      assert.deepStrictEqual({ head: now.head, listed: now.listed.get('main') }, { head: merged, listed: merged })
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
})
