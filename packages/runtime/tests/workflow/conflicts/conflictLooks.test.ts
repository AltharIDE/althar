import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, renameSync, writeFileSync } from 'node:fs'
import { type Server, createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { CodeHost, Repository } from '@althar/connectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Fiber, Result } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { fetchedInto } from '../../../src/kit/git/git'
import { Changes } from '../../../src/workflow/changes/changes'
import { type Began, makeBases } from '../../../src/workflow/conflicts/bases'
import { makeUnsentConflicts } from '../../../src/workflow/conflicts/unsentConflicts'
import { hosted, repository, tick, until } from '../../support/support'
import {
  FAILED,
  PASSED,
  ask,
  cards,
  git,
  given,
  hostOf,
  moveHostMainOn,
  moveMainOn,
  opened,
  rounds,
  runtimeWith,
  taskSays,
  titled,
  worktreeOf,
} from '../../support/conflictsSupport'

/*
 * What a look for conflicts merges, and what a card says of it: the pull
 * request's own branch, whatever its folder is on; why its lead isn't asked,
 * for as long as that stands and no longer; and a branch fetched to merge
 * with, alone, before its task is held, and once where its remote can't be
 * reached.
 */

const BRANCH = 'althar/add-a-retry'

/** The task's card: why its conflict wasn't asked of its lead, if it says. */
const unsentOf = (projectId: string) => Effect.map(cards(projectId), ([card]) => card?.conflictUnsent ?? null)

const says = (projectId: string, why: string | null) =>
  until(
    Effect.map(unsentOf(projectId), (one) => [one]),
    ([one]) => one === why,
  )

const runIs = (taskId: string, state: string) =>
  Effect.flatMap(SqlClient.SqlClient, (sql) => sql`UPDATE runs SET state = ${state} WHERE task_id = ${taskId}`)

describe('a pull request whose folder was switched to another branch', () => {
  it.live('is found to conflict by its own branch, and is its lead’s once its folder is back on it', () => {
    const { working, bare } = hosted()
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '[lead:resolve]')
      const { path } = yield* worktreeOf(taskId)
      // One of theirs, from before the change: it merges cleanly.
      git(path, 'switch', '-q', '-c', 'sam/idea', 'main')
      moveHostMainOn(working, bare)
      yield* says(projectId, `Its folder is on sam/idea now, not ${BRANCH}.`)
      assert.deepStrictEqual(yield* rounds(taskId), [])
      // Nor does pressing have its lead merge into what the folder is on.
      yield* (yield* Changes).resolveNow({ taskId }, true)
      yield* says(projectId, `Its folder is on sam/idea now, not ${BRANCH}.`)
      assert.deepStrictEqual(yield* rounds(taskId), [])
      git(path, 'switch', '-q', BRANCH)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
    }).pipe(Effect.provide(runtimeWith({ github: hostOf(bare, () => PASSED) })))
  })

  it.live('isn’t said to conflict where only what its folder is on does', () => {
    const { working, bare } = hosted()
    return Effect.gen(function* () {
      const { projectId, taskId } = yield* opened(working, '[lead:resolve]')
      const { path } = yield* worktreeOf(taskId)
      git(path, 'switch', '-q', '--detach', 'main')
      writeFileSync(join(path, 'other.txt'), 'theirs\n')
      git(path, 'add', '.')
      git(path, 'commit', '-q', '-m', 'An idea')
      writeFileSync(join(working, 'other.txt'), 'ours\n')
      git(working, 'add', '.')
      git(working, 'commit', '-q', '-m', 'Another')
      git(working, 'push', '-q', bare, 'main')
      // A whole look since it was pushed.
      yield* tick('Changes.sweep')
      assert.isNull(yield* unsentOf(projectId))
      assert.deepStrictEqual(yield* rounds(taskId), [])
    }).pipe(Effect.provide(runtimeWith({ github: hostOf(bare, () => PASSED) })))
  })
})

describe('a branch merging here whose folder is in the middle of a rebase', () => {
  it.live('is found to conflict by its own branch, and left until the rebase is over', () => {
    const working = repository()
    return Effect.gen(function* () {
      const projectId = yield* ask(
        working,
        'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit] [lead:resolve]',
        true,
      )
      const [task] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      const taskId = task?.taskId ?? ''
      const { path } = yield* worktreeOf(taskId)
      yield* runIs(taskId, 'suspended')
      moveMainOn(working)
      assert.throws(() => git(path, 'rebase', 'main'))
      yield* runIs(taskId, 'succeeded')
      yield* says(projectId, 'Its folder is in the middle of a rebase.')
      assert.deepStrictEqual(yield* rounds(taskId), [])
      git(path, 'rebase', '--abort')
      yield* titled(task?.threadId ?? '', 'The lead resolved the conflict with main, in change.txt')
    }).pipe(Effect.provide(runtimeWith()))
  })
})

describe('why a conflict wasn’t asked of its lead', () => {
  it.live('is said no more once the conflict is gone, though the person pressed Resolve now and turned the rule off', () => {
    const { working, bare } = hosted()
    // A host that hasn't worked it out: what Althar merges here says.
    const github = hostOf(bare, () => PASSED, undefined, { says: () => undefined })
    return Effect.gen(function* () {
      const { projectId, taskId } = yield* opened(working, '[lead:resolve]')
      const { path } = yield* worktreeOf(taskId)
      git(path, 'switch', '-q', '-c', 'sam/idea', 'main')
      const was = git(bare, 'rev-parse', 'main')
      moveHostMainOn(working, bare)
      yield* says(projectId, `Its folder is on sam/idea now, not ${BRANCH}.`)
      yield* taskSays(taskId, false)
      // The press takes back what the card said; its look says it again.
      yield* (yield* Changes).resolveNow({ taskId }, true)
      yield* until(
        Effect.map(unsentOf(projectId), (one) => [one]),
        ([one]) => one !== null,
      )
      git(bare, 'update-ref', 'refs/heads/main', was)
      yield* says(projectId, null)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('is said no more of a branch merging here once its rule is turned off', () => {
    const working = repository()
    return Effect.gen(function* () {
      const projectId = yield* ask(
        working,
        'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit] [lead:resolve]',
        true,
      )
      const [task] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      const taskId = task?.taskId ?? ''
      yield* runIs(taskId, 'suspended')
      moveMainOn(working)
      yield* says(projectId, 'It’s stopped.')
      yield* taskSays(taskId, false)
      yield* says(projectId, null)
    }).pipe(Effect.provide(runtimeWith()))
  })

  it('is kept by what it is about: one that is clean takes nothing from another, and what conflicts is said first', () => {
    const unsent = makeUnsentConflicts()
    const said = (why: string, checked = true) => ({ why, checked, shown: true, pressed: false })
    assert.deepStrictEqual(unsent.say('task', 'one', said('Couldn’t look.', false)), { isNew: true, shows: true })
    assert.deepStrictEqual(unsent.say('task', 'two', said('It’s stopped.')), { isNew: true, shows: true })
    assert.deepStrictEqual(unsent.say('task', 'three', said('It has no lead yet.')), { isNew: true, shows: false })
    assert.strictEqual(unsent.of('task')?.why, 'It’s stopped.')
    // Said again, it is where it was, and nothing new.
    assert.deepStrictEqual(unsent.say('task', 'two', said('It’s stopped.')), { isNew: false, shows: false })
    assert.isFalse(unsent.forget('task', 'three'))
    assert.isTrue(unsent.forget('task', 'two'))
    assert.strictEqual(unsent.of('task')?.why, 'Couldn’t look.')
    assert.isTrue(unsent.only('task', []))
    assert.isUndefined(unsent.of('task'))
  })
})

describe('the branch a pull request goes into', () => {
  it.live('is merged as its host has it, though it moved as the host was asked', () => {
    const { working, bare } = hosted()
    let moves = false
    let broken = false
    const github = hostOf(bare, () => (broken ? FAILED : PASSED), undefined, {
      // Asked, its host has main moved on and the checks failing, both since what was fetched before.
      says: () => {
        if (!moves) return undefined
        moves = false
        broken = true
        moveHostMainOn(working, bare)
        return undefined
      },
    })
    return Effect.gen(function* () {
      const { projectId, threadId } = yield* opened(working, '[lead:resolve]')
      moves = true
      yield* (yield* Changes).resolveNow({ projectId })
      // One ask for both: not the checks first, as of a pull request that merges cleanly.
      yield* titled(threadId, 'PR #1 conflicts with main, in change.txt, and test failed.')
      assert.isFalse((yield* given(threadId)).some((body) => body.startsWith('Checks failed')))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  const commit = (cwd: string, file: string) => {
    writeFileSync(join(cwd, file), `${file}\n`)
    git(cwd, 'add', '.')
    git(cwd, 'commit', '-q', '-m', file)
  }
  const made = (root: string, name: string) => {
    const path = join(root, name)
    mkdirSync(path)
    git(path, 'init', '-q', '-b', 'main')
    commit(path, 'a.txt')
    return path
  }

  it.live('is fetched alone, not the submodule that moved with it, whose own remote is gone', () => {
    const root = mkdtempSync(join(tmpdir(), 'althar-fetched-'))
    const [part, host] = [made(root, 'part'), made(root, 'host')]
    const files = ['-c', 'protocol.file.allow=always']
    git(host, ...files, 'submodule', '--quiet', 'add', part, 'part')
    git(host, 'commit', '-q', '-m', 'With a part')
    execFileSync('git', [...files, 'clone', '-q', '--recurse-submodules', host, join(root, 'clone')], { stdio: 'pipe' })
    commit(part, 'b.txt')
    git(join(host, 'part'), ...files, 'pull', '-q')
    git(host, 'commit', '-q', '-a', '-m', 'The part moved')
    renameSync(part, join(root, 'gone'))
    return Effect.gen(function* () {
      const at = yield* fetchedInto(join(root, 'clone'), { url: host, header: null }, 'main', 'refs/remotes/origin/main')
      assert.strictEqual(at, git(host, 'rev-parse', 'main'))
    })
  })

  it.live('is asked for once in a sweep where its remote can’t be reached, whichever branch it is', () => {
    const root = mkdtempSync(join(tmpdir(), 'althar-unreached-'))
    const [clone, remote] = [made(root, 'clone'), made(root, 'remote')]
    git(remote, 'branch', 'next')
    renameSync(remote, `${remote}.away`)
    const host = { pushTarget: () => Effect.succeed({ url: remote, header: null }) } as unknown as CodeHost
    const bases = makeBases(1_000)
    const tip = (branch: string, began: Began) =>
      Effect.result(
        bases.tipOf({ path: clone, binding: 'b' }, host, {} as Repository, { branch, ref: `origin/${branch}` }, { fresh: false, began }),
      )
    return Effect.gen(function* () {
      const began = yield* bases.begins
      assert.isTrue(Result.isFailure(yield* tip('main', began)))
      renameSync(`${remote}.away`, remote)
      assert.isTrue(Result.isFailure(yield* tip('next', began)))
      // The next sweep asks it again.
      assert.isTrue(Result.isSuccess(yield* tip('next', yield* bases.begins)))
      // One its remote answers it hasn't is that branch's alone.
      assert.isTrue(Result.isFailure(yield* tip('nowhere', yield* bases.begins)))
      assert.isTrue(Result.isSuccess(yield* tip('main', yield* bases.begins)))
    })
  })

  it.effect('stands for a look as it was when the look began, however long that waited for its task', () => {
    const root = mkdtempSync(join(tmpdir(), 'althar-waited-'))
    const [clone, remote] = [made(root, 'clone'), made(root, 'remote')]
    let asked = 0
    const host = { pushTarget: () => Effect.sync(() => ((asked += 1), { url: remote, header: null })) } as unknown as CodeHost
    const bases = makeBases(1_000)
    const tip = (began: Began) =>
      bases.tipOf({ path: clone, binding: 'b' }, host, {} as Repository, { branch: 'main', ref: 'origin/main' }, { fresh: false, began })
    return Effect.gen(function* () {
      yield* tip(yield* bases.begins)
      yield* TestClock.adjust('900 millis')
      const began = yield* bases.begins
      yield* tip(began)
      yield* TestClock.adjust('1 hour')
      yield* tip(began)
      assert.strictEqual(asked, 1)
      yield* tip(yield* bases.begins)
      assert.strictEqual(asked, 2)
    })
  })

  it.live('is fetched again once it moved, though a fetch of it from before that ended after', () => {
    const root = mkdtempSync(join(tmpdir(), 'althar-moved-'))
    const [clone, remote] = [made(root, 'clone'), made(root, 'remote')]
    const host = { pushTarget: () => Effect.succeed({ url: remote, header: null }) } as unknown as CodeHost
    const bases = makeBases(60_000)
    const tip = (began: Began) =>
      bases.tipOf({ path: clone, binding: 'b' }, host, {} as Repository, { branch: 'main', ref: 'origin/main' }, { fresh: false, began })
    return Effect.gen(function* () {
      const fetching = yield* Effect.forkChild(tip(yield* bases.begins))
      // Seen to move once git was asked, before it answers.
      while ((yield* bases.begins).nth === 0) yield* Effect.yieldNow
      bases.moved()
      const old = yield* Fiber.join(fetching)
      commit(remote, 'b.txt')
      const now = yield* tip(yield* bases.begins)
      assert.notStrictEqual(now, old)
      assert.strictEqual(now, git(remote, 'rev-parse', 'main'))
    })
  })

  it.live('is fetched with its task let go, so a host that hangs keeps nothing of the task’s waiting, nor the news of its checks', () => {
    const { working, bare } = hosted()
    let url = bare
    let asked = 0
    const hangs: Server = createServer(() => void (asked += 1))
    const github = hostOf(bare, () => PASSED, undefined, {
      says: () => undefined,
      pushUrlNow: () => url,
      // Git hangs from its pull request's opening on: the first look at it never has what it goes into.
      waitsFor: (method) =>
        Effect.sync(() => {
          if (method === 'openChange') url = `http://127.0.0.1:${(hangs.address() as AddressInfo).port}/api.git`
        }),
    })
    return Effect.gen(function* () {
      yield* Effect.promise(() => new Promise<void>((listening) => hangs.listen(0, '127.0.0.1', listening)))
      const { projectId, taskId } = yield* opened(working, '[lead:resolve]')
      yield* until(
        Effect.sync(() => [asked]),
        ([times]) => (times ?? 0) > 0,
      )
      // What takes the task to itself goes at once: this press waits for no one.
      const changes = yield* Changes
      yield* changes.exclusive(taskId, Effect.void).pipe(Effect.timeout('5 seconds'))
      assert.strictEqual((yield* cards(projectId))[0]?.change?.checks?.outcome, 'passed')
    }).pipe(
      Effect.ensuring(
        Effect.sync(() => {
          hangs.closeAllConnections()
          hangs.close()
        }),
      ),
      Effect.provide(runtimeWith({ github })),
    )
  })
})
