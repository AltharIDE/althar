import { identify } from '@althar/testing'
import { execFileSync } from 'node:child_process'
import { appendFileSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { fakeConnectors, HOST, hosted, notices, runtime, until } from '../../support/support'

/*
 * What a task's branch has that its merged pull request didn't, where its commits aren't the ones that went up any more:
 * amended, rebased or made one since. What nobody saw keeps its task open; the same work under other commits doesn't,
 * however the host merged it.
 */

const runtimeWith = (github: FakeService) =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        ':memory:',
        {},
        { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1), idle: { reports: Duration.hours(1) } },
      ),
    ),
  )

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', ...args], { cwd })
    .toString()
    .trim()

const commitIn = (path: string, file: string, line: string) => {
  appendFileSync(join(path, file), `${line}\n`)
  git(path, 'add', '-A')
  git(path, 'commit', '-q', '-m', line)
}

const cloned = (bare: string) => {
  const clone = mkdtempSync(join(tmpdir(), 'althar-host-'))
  execFileSync('git', ['clone', '-q', bare, clone])
  return clone
}

const BRANCH = 'althar/add-a-retry'

/** The host merges it: a merge commit, or its change as one commit. */
const mergedOnHost = (bare: string, how: 'merge' | 'squash') => {
  const clone = cloned(bare)
  if (how === 'merge') git(clone, 'merge', '-q', '--no-ff', '--no-edit', `origin/${BRANCH}`)
  else {
    git(clone, 'merge', '-q', '--squash', `origin/${BRANCH}`)
    git(clone, 'commit', '-q', '-m', 'Squashed')
  }
  git(clone, 'push', '-q', 'origin', 'main')
}

/** Main moves on, on the host and as the task's repository last saw it. */
const mainMovesOn = (bare: string, path: string, file = 'elsewhere.txt') => {
  const clone = cloned(bare)
  commitIn(clone, file, 'Elsewhere')
  git(clone, 'push', '-q', 'origin', 'main')
  git(path, 'fetch', '-q', bare, '+main:refs/remotes/origin/main')
}

/** A task whose pull request is open with two commits pushed; `after` is what happens to its branch, then the host merges it. */
const settling = (how: 'merge' | 'squash', after: (at: { readonly path: string; readonly bare: string }) => unknown) => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  return Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const coordinator = yield* Coordinator
    const threadId = yield* coordinator.thread(project.projectId)
    const body = 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]'
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
    const [ready] = yield* until(
      Effect.gen(function* () {
        const snapshot = yield* Effect.orDie((yield* Queries).coordinator(project.projectId))
        return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
      }),
      (all) => all[0]?.phase === 'ready' && all[0].change !== null,
    )
    const task = ready ?? assert.fail('no card')
    const sql = yield* SqlClient.SqlClient
    const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId}`
    const path = folder?.path ?? ''
    assert.strictEqual(git(path, 'rev-parse', '--abbrev-ref', 'HEAD'), BRANCH)
    // A second commit, pushed as Althar pushes: what the branch is at on its host is recorded as what it sent last.
    commitIn(path, 'backoff.txt', 'Backoff')
    git(path, 'push', '-q', bare, `HEAD:refs/heads/${BRANCH}`)
    after({ path, bare })
    yield* sql`UPDATE repository_changes SET head_commit = ${git(bare, 'rev-parse', BRANCH)}`
    mergedOnHost(bare, how)
    github.mergeByHand(1)
    yield* (yield* Changes).refresh(task.taskId)
    const standing = Effect.gen(function* () {
      const [row] = yield* sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task.taskId}`
      const said = (yield* notices(task.threadId)).find((notice) => notice.title?.startsWith('Not done yet') === true)
      return row?.state === 'done' ? ['done'] : said === undefined ? [] : [said.title]
    })
    const [stands] = yield* until(standing, (all) => all.length > 0)
    return stands
  }).pipe(Effect.provide(runtimeWith(github)))
}

const ONE = 'Not done yet: 1 commit in no pull request.'

describe('a task whose branch was written again after it went up, once its pull request merges', () => {
  it.live('isn’t done where its last commit was amended with more, however it merged', () =>
    Effect.gen(function* () {
      const amended = ({ path }: { readonly path: string }) => {
        appendFileSync(join(path, 'backoff.txt'), 'Jitter\n')
        git(path, 'commit', '-q', '-a', '--amend', '-m', 'Backoff, with jitter')
      }
      assert.strictEqual(yield* settling('merge', amended), ONE)
      assert.strictEqual(yield* settling('squash', amended), ONE)
    }),
  )

  it.live('isn’t done where it was rebased and given one more commit', () =>
    Effect.gen(function* () {
      const stands = yield* settling('squash', ({ path, bare }) => {
        mainMovesOn(bare, path)
        git(path, 'rebase', '-q', 'origin/main')
        commitIn(path, 'jitter.txt', 'Jitter')
      })
      assert.strictEqual(stands, ONE)
    }),
  )

  it.live('is done where only its words were, or it was rebased as it was, and squashed on its host', () =>
    Effect.gen(function* () {
      assert.strictEqual(yield* settling('squash', ({ path }) => git(path, 'commit', '-q', '--amend', '-m', 'Back off')), 'done')
      const rebased = ({ path, bare }: { readonly path: string; readonly bare: string }) => {
        mainMovesOn(bare, path)
        git(path, 'rebase', '-q', 'origin/main')
      }
      assert.strictEqual(yield* settling('squash', rebased), 'done')
    }),
  )

  it.live('is done where its commits were made one, as they were or rebased onto a main that moved on', () =>
    Effect.gen(function* () {
      const one = (path: string, base: string) => {
        git(path, 'reset', '-q', '--soft', base)
        git(path, 'commit', '-q', '-m', 'A retry, with a backoff')
      }
      assert.strictEqual(yield* settling('squash', ({ path }) => one(path, 'HEAD~2')), 'done')
      const onto = ({ path, bare }: { readonly path: string; readonly bare: string }) => {
        mainMovesOn(bare, path)
        one(path, 'HEAD~2')
        git(path, 'rebase', '-q', 'origin/main')
        // Its commit is no one's by its change, and its files are neither side's: only merging it says that main has it all.
        const clone = cloned(bare)
        git(clone, 'merge', '-q', '--squash', `origin/${BRANCH}`)
        git(clone, 'commit', '-q', '-m', 'Squashed')
        commitIn(clone, 'more.txt', 'More')
        git(clone, 'push', '-q', 'origin', 'HEAD:refs/heads/ahead')
        git(path, 'fetch', '-q', bare, '+ahead:refs/remotes/origin/main')
      }
      assert.strictEqual(yield* settling('squash', onto), 'done')
    }),
  )

  it.live('is done where it was rebased and pushed again before it merged', () =>
    Effect.gen(function* () {
      const stands = yield* settling('squash', ({ path, bare }) => {
        mainMovesOn(bare, path)
        git(path, 'rebase', '-q', 'origin/main')
        git(path, 'push', '-q', '--force', bare, `HEAD:refs/heads/${BRANCH}`)
      })
      assert.strictEqual(stands, 'done')
    }),
  )
})

describe('a task whose folder isn’t there, or isn’t on its branch, as its pull request merges', () => {
  it.live('isn’t done while its branch has a commit after it, and is where it has none', () =>
    Effect.gen(function* () {
      const gone = (after: boolean) => (at: { readonly path: string }) => {
        if (after) commitIn(at.path, 'jitter.txt', 'Jitter')
        rmSync(at.path, { recursive: true, force: true })
      }
      assert.strictEqual(yield* settling('squash', gone(true)), ONE)
      assert.strictEqual(yield* settling('squash', gone(false)), 'done')
      const elsewhere = ({ path }: { readonly path: string }) => {
        commitIn(path, 'jitter.txt', 'Jitter')
        git(path, 'switch', '-q', '--detach', 'main')
      }
      assert.strictEqual(yield* settling('squash', elsewhere), ONE)
    }),
  )
})
