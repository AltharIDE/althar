import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { ConnectorFailed } from '@althar/connectors'
import type { FakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Instance } from '../../../src/store/instance/instance'
import { Policies } from '../../../src/policy/policies'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { hosted, items, notices, settle, turns, until } from '../../support/support'
import {
  runtimeWith,
  git,
  cards,
  worktreeOf,
  rounds,
  asked,
  titled,
  type Checks,
  PASSED,
  RUNNING,
  FAILED,
  holdsMain,
  holdsFix,
  hostOf,
  moveHostMainOn,
  opened,
  given,
  fixedHere,
} from '../../support/conflictsSupport'

describe('a conflict its pull request’s host reports, and the checks on its merge', () => {
  for (const state of ['failed', 'cancelled'] as const) {
    it.live(`waits for both ${state} merge checks to rerun while the host still shows their original results`, () => {
      const { working, bare } = hosted()
      let results: Checks = RUNNING
      const github = hostOf(bare, (sha) => (holdsMain(bare, sha) ? results : PASSED))
      const reruns: Array<string> = []
      const slow: FakeService = {
        ...github,
        rerun: (_repository, check) => Effect.sync(() => (reruns.push(check.name), true)),
      }
      return Effect.gen(function* () {
        const { taskId, threadId } = yield* opened(working, '[lead:resolve] [lead:fix]')
        moveHostMainOn(working, bare)
        yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
        results = [
          { name: 'unit', state },
          { name: 'lint', state },
        ]
        yield* titled(threadId, `Running 2 ${state} checks on PR #1 again.`)
        yield* (yield* Changes).refresh(taskId)
        assert.deepStrictEqual(reruns, ['unit', 'lint'])
        assert.strictEqual((yield* rounds(taskId))[0]?.state, 'checking')
        assert.isFalse((yield* asked(threadId)).some((body) => body.startsWith('Checks failed on the merge')))
        results = PASSED
        yield* titled(threadId, 'The checks passed on PR #1.')
        assert.strictEqual((yield* rounds(taskId))[0]?.state, 'resolved')
      }).pipe(Effect.provide(runtimeWith({ github: slow })))
    })
  }

  it.live('gives a merge to the person when its checks become unreadable', () => {
    const { working, bare } = hosted()
    let readable = true
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) ? RUNNING : PASSED))
    const restricted: FakeService = {
      ...github,
      checks: (repository, sha) =>
        readable
          ? github.checks(repository, sha)
          : Effect.fail(new ConnectorFailed({ product: 'github', reason: 'not_found', status: 404, message: 'Checks are private' })),
    }
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'checking')
      readable = false
      yield* (yield* Changes).refresh(taskId)
      yield* titled(threadId, "Can't read the checks on what was pushed to PR #1.")
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'resolved')
      assert.isFalse((yield* asked(threadId)).some((body) => body.startsWith('Checks failed on the merge')))
    }).pipe(Effect.provide(runtimeWith({ github: restricted })))
  })

  it.live('ends a round when the host reports new commits on the resolved branch', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) ? RUNNING : PASSED))
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      const branch = 'althar/add-a-retry'
      const merged = git(bare, 'rev-parse', branch)
      git(working, 'fetch', bare, branch)
      git(working, 'switch', '--detach', 'FETCH_HEAD')
      writeFileSync(join(working, 'next.txt'), 'A contributor added this after the resolution was pushed.\n')
      git(working, 'add', 'next.txt')
      git(working, 'commit', '-q', '-m', 'Follow up on the resolution')
      git(working, 'push', bare, `HEAD:refs/heads/${branch}`)
      git(working, 'switch', 'main')
      yield* (yield* Changes).refresh(taskId)
      const [round] = yield* until(rounds(taskId), (all) => all[0]?.state === 'resolved')
      assert.strictEqual(round?.pushedHead, merged)
      assert.notStrictEqual(git(bare, 'rev-parse', branch), merged)
      assert.lengthOf(yield* asked(threadId), 1)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  for (const reruns of [true, false]) {
    it.live(`leaves cancelled merge checks to the person without asking for a code fix (reruns: ${reruns})`, () => {
      const { working, bare } = hosted()
      const github = hostOf(bare, (sha) =>
        holdsMain(bare, sha) ? [{ name: 'test', state: 'cancelled', ...(reruns ? {} : { rerun: false as const }) }] : PASSED,
      )
      return Effect.gen(function* () {
        const { projectId, taskId, threadId } = yield* opened(working, '[lead:resolve]')
        moveHostMainOn(working, bare)
        yield* titled(threadId, 'The checks on PR #1 were cancelled.')
        yield* (yield* Changes).refresh(taskId)
        const [round] = yield* rounds(taskId)
        assert.deepStrictEqual([round?.state, round?.attempt], ['resolved', 1])
        assert.lengthOf(github.reruns, reruns ? 1 : 0)
        assert.isFalse((yield* given(threadId)).some((body) => body.startsWith('Checks failed on the merge')))
        assert.isFalse((yield* notices(threadId)).some((note) => note.title?.startsWith('0 checks failed')))
        const [card] = yield* cards(projectId)
        assert.strictEqual(card?.change?.checks?.outcome, 'failed')
        assert.strictEqual(card?.change?.checks?.failed, 0)
      }).pipe(Effect.provide(runtimeWith({ github })))
    })
  }

  it.live('leaves a fix the lead made to the person when they interrupt it before its turn ends, and pushes nothing', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) && !holdsFix(bare, sha) ? FAILED : PASSED))
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve] [lead:fix-hold]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'test failed on PR #1.')
      const merge = git(bare, 'rev-parse', 'althar/add-a-retry')
      yield* fixedHere(taskId)
      yield* (yield* Changes).leadStopped({ threadId }, 'interrupted')
      yield* (yield* Sessions).interrupt(threadId)
      const said = (yield* notices(threadId)).find((notice) => notice.title === 'The lead fixed the checks on the merge.')
      assert.strictEqual(said?.description, 'Not pushed to PR #1.')
      yield* Effect.sleep('300 millis')
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), merge)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('waits for the person to push a fix where they said something to the lead meanwhile', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) && !holdsFix(bare, sha) ? FAILED : PASSED))
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve] [lead:fix-hold]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'test failed on PR #1.')
      const merge = git(bare, 'rev-parse', 'althar/add-a-retry')
      yield* fixedHere(taskId)
      yield* (yield* Sessions).send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId,
        body: 'Keep the old name too.',
        disposition: 'interrupt_and_continue',
      })
      yield* titled(threadId, 'The lead fixed the checks on the merge.')
      const said = (yield* notices(threadId)).find((notice) => notice.title === 'The lead fixed the checks on the merge.')
      assert.strictEqual(said?.description, 'Not pushed to PR #1.')
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), merge)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('gives the checks to the person when the lead commits no fix, after its one more try', () => {
    const { working, bare } = hosted()
    // A check that failed with no log to pass on.
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) ? [{ name: 'test', state: 'failed' }] : PASSED))
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'test failed on PR #1.')
      yield* titled(threadId, 'The lead couldn’t fix the checks on the merge.')
      const [round] = yield* rounds(taskId)
      assert.deepStrictEqual([round?.state, round?.attempt], ['failed', 2])
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('has the lead fix the checks that fail on the merge, within the round, and pushes the fix too', () => {
    const { working, bare } = hosted()
    // The merge breaks a check, which the lead's fix mends.
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) && !holdsFix(bare, sha) ? FAILED : PASSED))
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '[lead:resolve] [lead:fix]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'test failed on PR #1.')
      yield* titled(threadId, 'The lead fixed the checks on the merge, and pushed the fix to PR #1.')
      assert.isTrue(holdsFix(bare, 'althar/add-a-retry'))
      yield* titled(threadId, 'The checks passed on PR #1.')
      const [round] = yield* rounds(taskId)
      assert.deepStrictEqual(
        [round?.state, round?.attempt, round?.pushedHead],
        ['resolved', 2, git(bare, 'rev-parse', 'althar/add-a-retry')],
      )
      // Told within the round that Althar pushes the fix, never that the person does.
      const said = yield* given(threadId)
      const fix = said.filter((body) => body.startsWith('Checks failed on the merge Althar pushed to PR #1: test.'))
      assert.strictEqual(fix.length, 1)
      assert.include(fix[0], 'FAIL limit.test.ts')
      assert.include(fix[0], 'commit the fix as one commit on top of the merge, with nothing else: Althar pushes it to PR #1 too.')
      assert.isFalse(said.some((body) => body.includes('the person looks at it and pushes it')))
      yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0]?.change?.unpushed === 0)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('has the lead fix the checks on the merge within the round on a new day, told the time first', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) && !holdsFix(bare, sha) ? FAILED : PASSED))
    // The person's day moves on once the merge is up, as at midnight: the lead's next turn is told the time before the round's ask.
    const zone = () => (holdsMain(bare, 'althar/add-a-retry') ? 'Etc/GMT-14' : 'Etc/GMT+12')
    return Effect.gen(function* () {
      const { threadId } = yield* opened(working, '[lead:resolve] [lead:fix]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead fixed the checks on the merge, and pushed the fix to PR #1.')
      assert.isTrue(holdsFix(bare, 'althar/add-a-retry'))
      const fix = (yield* turns(threadId)).find((turn) => turn.prompt?.includes('Checks failed on the merge Althar pushed') === true)
      assert.match(fix?.prompt ?? '', /^\(It is now .+ on the person's computer\.\)\n\nChecks failed on the merge Althar pushed to PR #1/)
    }).pipe(Effect.provide(runtimeWith({ github }, {}, undefined, {}, undefined, zone)))
  })

  it.live('gives the round to the person when the checks fail on the fix too', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) ? FAILED : PASSED))
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '[lead:resolve] [lead:fix]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead fixed the checks on the merge, and pushed the fix to PR #1.')
      yield* until(notices(threadId), (all) => all.filter((notice) => notice.title === 'test failed on PR #1.').length === 2)
      const [round] = yield* rounds(taskId)
      assert.deepStrictEqual([round?.state, round?.attempt], ['failed', 2])
      const last = (yield* notices(threadId)).at(-1)
      assert.deepStrictEqual([last?.severity, last?.description], ['warning', undefined])
      // Asked to fix them once, and not told again, by the round or as failed checks always are.
      yield* Effect.sleep('500 millis')
      const said = yield* given(threadId)
      assert.strictEqual(said.filter((body) => body.startsWith('Checks failed')).length, 1)
      // Needs you.
      yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('waits for the person to push a fix the lead committed other work after', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) && !holdsFix(bare, sha) ? FAILED : PASSED))
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '[lead:resolve] [lead:fix-more]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      const merge = git(bare, 'rev-parse', 'althar/add-a-retry')
      yield* titled(threadId, 'test failed on PR #1.')
      yield* titled(threadId, 'The lead fixed the checks on the merge.')
      const said = (yield* notices(threadId)).find((notice) => notice.title === 'The lead fixed the checks on the merge.')
      assert.strictEqual(said?.description, 'Not pushed to PR #1.')
      // Neither the fix nor what came after it went up.
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), merge)
      const [round] = yield* rounds(taskId)
      assert.deepStrictEqual([round?.state, round?.attempt, round?.pushedHead], ['resolved', 2, merge])
      yield* until(cards(projectId), (all) => all[0]?.change?.unpushed === 2)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('leaves the checks to the person once they stop the lead, and doesn’t start it again for them', () => {
    const { working, bare } = hosted()
    let merged: Checks = RUNNING
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) ? merged : PASSED))
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const { taskId, threadId } = yield* opened(working, '[lead:resolve] [lead:fix]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'checking')
      // The person stops the lead while the checks run, as the window's Stop does.
      yield* until(
        Effect.map(sessions.running(threadId), (running) => (Option.isSome(running) ? [running.value] : [])),
        (running) => running.length === 1,
      )
      const [{ n: started } = { n: 0 }] = yield* sql<{
        n: number
      }>`SELECT count(*) AS n FROM provider_sessions WHERE thread_id = ${threadId}`
      yield* sessions.stop(threadId)
      yield* (yield* Changes).leadStopped({ threadId })
      yield* titled(threadId, 'You stopped the lead. The checks on PR #1 are yours.')
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'resolved')
      // The checks fail: the thread says so, and the lead isn't started again to fix them.
      merged = FAILED
      yield* until(items(threadId), (all) =>
        all.some((item) => item.kind === 'arrival' && item.content.kind === 'checks' && item.content.failed === 1),
      )
      yield* Effect.sleep('500 millis')
      assert.isTrue(Option.isNone(yield* sessions.running(threadId)))
      assert.strictEqual(
        (yield* sql<{ n: number }>`SELECT count(*) AS n FROM provider_sessions WHERE thread_id = ${threadId}`)[0]?.n,
        started,
      )
      assert.isFalse((yield* asked(threadId)).some((body) => body.startsWith('Checks failed')))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('leaves the checks to the person who stops the lead before Althar has seen them start, and doesn’t start it again', () => {
    const { working, bare } = hosted()
    // The merge's checks aren't there yet as the person stops the lead: their host hasn't said they run.
    let merged: Checks | undefined = undefined
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) ? merged : PASSED))
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const { threadId } = yield* opened(working, '[lead:resolve] [lead:fix]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      yield* until(
        Effect.map(sessions.running(threadId), (running) => (Option.isSome(running) ? [running.value] : [])),
        (running) => running.length === 1,
      )
      const [{ n: started } = { n: 0 }] = yield* sql<{
        n: number
      }>`SELECT count(*) AS n FROM provider_sessions WHERE thread_id = ${threadId}`
      yield* sessions.stop(threadId)
      yield* (yield* Changes).leadStopped({ threadId })
      yield* titled(threadId, 'You stopped the lead. The checks on PR #1 are yours.')
      // Then they run, and fail: they are the person's still, as the commit was pushed before they stopped the lead.
      merged = FAILED
      yield* until(items(threadId), (all) =>
        all.some((item) => item.kind === 'arrival' && item.content.kind === 'checks' && item.content.failed === 1),
      )
      yield* Effect.sleep('500 millis')
      assert.isTrue(Option.isNone(yield* sessions.running(threadId)))
      assert.strictEqual(
        (yield* sql<{ n: number }>`SELECT count(*) AS n FROM provider_sessions WHERE thread_id = ${threadId}`)[0]?.n,
        started,
      )
      assert.isFalse((yield* asked(threadId)).some((body) => body.startsWith('Checks failed')))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('gives the round to the person when they stop listening, and a later conflict starts another', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) ? RUNNING : PASSED))
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, taskId, threadId } = yield* opened(working, '[lead:resolve]')
      const url = (yield* cards(projectId))[0]?.change?.url ?? ''
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      // Its checks never finish, and the person stops listening to it.
      yield* (yield* Changes).stopListening(taskId, url)
      yield* titled(threadId, 'No longer following the checks on PR #1.')
      assert.deepStrictEqual(
        (yield* rounds(taskId)).map((round) => round.state),
        ['resolved'],
      )
      // Listened to again, as opening its pull request again does, a new conflict is the lead's once more.
      yield* sql`UPDATE external_links SET listening = 1 WHERE task_id = ${taskId}`
      moveHostMainOn(working, bare, 'rate limits, again\n')
      yield* until(rounds(taskId), (all) => all.length === 2)
      yield* until(asked(threadId), (all) => all.length === 2)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('waits for the person to push a merge the lead committed more than a fix on top of', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '[lead:resolve-more]')
      const before = git(bare, 'rev-parse', 'althar/add-a-retry')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt.')
      const said = (yield* notices(threadId)).find((notice) => notice.title === 'The lead resolved the conflict with main, in change.txt.')
      assert.strictEqual(said?.description, 'Not pushed to PR #1.')
      // Neither the merge nor what came after it went up.
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), before)
      const [round] = yield* rounds(taskId)
      assert.deepStrictEqual([round?.state, round?.pushedHead], ['resolved', null])
      const [waiting] = yield* until(cards(projectId), (all) => all[0]?.change?.unpushed === 4)
      const here = git((yield* worktreeOf(taskId)).path, 'rev-parse', 'HEAD')
      assert.strictEqual(waiting?.change?.localHead, here)
      // Nor does it as Althar starts, only as the person has the project's commits pushed.
      const changes = yield* Changes
      yield* changes.pushNow({})
      yield* settle()
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), before)
      yield* changes.pushNow({ projectId })
      yield* settle()
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), here)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('waits for the person to push the merge where the branch has other commits the pull request doesn’t', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare)
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '[lead:fix] [lead:resolve]')
      // Every push the person's, as before a lead's commits went up on their own (ADR-072): the lead fixed a check and
      // committed it, for the person to push, not as its turn ends.
      yield* (yield* Policies).set(projectId, { pushCommits: false }, (yield* Instance).personId)
      github.setChecks(1, FAILED)
      yield* until(cards(projectId), (all) => all[0]?.change?.unpushed === 1)
      const before = git(bare, 'rev-parse', 'althar/add-a-retry')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt.')
      // Neither the merge nor the fix went up: both wait for the person's push.
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), before)
      const [round] = yield* rounds(taskId)
      assert.deepStrictEqual([round?.state, round?.pushedHead], ['resolved', null])
      const [waiting] = yield* until(cards(projectId), (all) => (all[0]?.change?.unpushed ?? 0) > 1)
      assert.strictEqual(waiting?.change?.localHead, git((yield* worktreeOf(taskId)).path, 'rev-parse', 'HEAD'))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })
})
