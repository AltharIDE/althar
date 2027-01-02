import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import { BUILT, DESCRIBED, played, script, type Turn } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Instance } from '../../../src/store/instance/instance'
import { Policies } from '../../../src/policy/policies'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { hosted, notices, settle, until } from '../../support/support'
import {
  runtimeWith,
  git,
  conflictsIn,
  cards,
  worktreeOf,
  rounds,
  asked,
  PUSHED_FOR_IT,
  briefOf,
  titled,
  taskSays,
  type Checks,
  PASSED,
  RUNNING,
  FAILED,
  holdsMain,
  hostOf,
  moveHostMainOn,
  opened,
  given,
  mergedHere,
} from '../../support/conflictsSupport'

/** Its lead does the task, committing it, and reports it with its pull request's description. */
const did: Turn = [
  { commit: 'change.txt', message: 'Change it' },
  { call: 'finish_step', input: { summary: 'Did the task.', built: BUILT, descriptions: [{ text: DESCRIBED }] } },
]

describe('a conflict its pull request’s host reports', () => {
  it.live('is resolved by the lead, pushed by Althar, and done once its checks pass', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '[lead:resolve]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      const [note] = yield* asked(threadId)
      assert.include(note, 'merge origin/main into it, which Althar has fetched')
      assert.include(note, "Merge, don't rebase: a branch that was pushed can't be rewritten.")
      assert.include(note, 'Commit the merge as soon as the conflicts are settled and the quick checks pass')
      assert.include(note, "don't end your turn with the merge uncommitted, or while you wait on something running in the background")
      assert.include(note, "Althar pushes the merge and that fix to PR #1. Don't push it yourself.")
      // Its brief says what Althar pushes for it, and that it never pushes itself.
      assert.include(yield* briefOf(threadId), PUSHED_FOR_IT)
      // The pull request has the merge, and conflicts no more.
      assert.strictEqual(git(bare, 'merge-base', '--is-ancestor', 'main', 'althar/add-a-retry'), '')
      assert.isFalse(conflictsIn(bare, 'main', 'althar/add-a-retry'))
      // The checks on it settle the round.
      yield* titled(threadId, 'The checks passed on PR #1.')
      const [round] = yield* rounds(taskId)
      assert.deepStrictEqual(
        [round?.state, round?.attempt, round?.pushedHead],
        ['resolved', 1, git(bare, 'rev-parse', 'althar/add-a-retry')],
      )
      // Nothing left to push, and it waits on the person to merge it.
      yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0]?.change?.unpushed === 0)
      // Asked once, though the host said so on every look until the merge was pushed.
      assert.strictEqual((yield* asked(threadId)).length, 1)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('leaves it to the person where the task says so, though its project has its leads resolve conflicts', () => {
    const { working, bare } = hosted()
    let heard = 0
    const github = hostOf(
      bare,
      () => PASSED,
      () => void (heard += 1),
    )
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      const pushed = git(bare, 'rev-parse', 'althar/add-a-retry')
      yield* taskSays(taskId, false)
      moveHostMainOn(working, bare)
      // Heard a few times over that it conflicts, nothing is asked of the lead, and nothing pushed.
      yield* until(
        Effect.sync(() => [heard]),
        ([times]) => (times ?? 0) >= 3,
      )
      assert.deepStrictEqual(yield* rounds(taskId), [])
      assert.deepStrictEqual(yield* asked(threadId), [])
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), pushed)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('leaves a merge the lead made to the person when they interrupt it before its turn ends, and pushes nothing', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve-hold]')
      const pushed = git(bare, 'rev-parse', 'althar/add-a-retry')
      moveHostMainOn(working, bare)
      yield* mergedHere(taskId)
      // As the window's interrupt does: the round is handed over, then the lead interrupted.
      yield* (yield* Changes).leadStopped({ threadId }, 'interrupted')
      yield* (yield* Sessions).interrupt(threadId)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt.')
      const said = (yield* notices(threadId)).find((notice) => notice.title === 'The lead resolved the conflict with main, in change.txt.')
      assert.strictEqual(said?.description, 'Not pushed to PR #1.')
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'resolved')
      yield* Effect.sleep('300 millis')
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), pushed)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('leaves a merge to the person who stopped the lead while what follows its turn’s end still waited', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    let press = () => {}
    const pressed = new Promise<void>((resolve) => (press = resolve))
    // Its merge committed, its turn ends only once the stop is on the record.
    const merges: Turn = [{ merge: 'main' }, { call: 'read_pull_request', input: () => pressed.then(() => ({})) }]
    const lead = script({ lead: [did, merges] })
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '')
      const pushed = git(bare, 'rev-parse', 'althar/add-a-retry')
      moveHostMainOn(working, bare)
      yield* mergedHere(taskId)
      // As the press records it at once, whatever holds the task then: here nothing but the record says it.
      const sql = yield* SqlClient.SqlClient
      const [link] = yield* sql<{ id: string; projectId: string }>`SELECT id, project_id FROM external_links WHERE task_id = ${taskId}`
      const at = new Date().toISOString()
      yield* sql`INSERT INTO observations ${sql.insert({
        id: `obs_${'7'.repeat(32)}`,
        projectId: link?.projectId ?? '',
        subjectType: 'external_link',
        subjectId: link?.id ?? '',
        kind: 'taken',
        payload: JSON.stringify({ id: `taken:${at}`, how: 'stopped' }),
        source: 'althar',
        observedAt: at,
      })}`
      press()
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt.')
      yield* settle()
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'resolved')
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), pushed)
      played(lead)
    }).pipe(Effect.provide(runtimeWith({ github }, {}, undefined, { script: lead })))
  })

  it.live('never pushes a merge with the markers left in, in a file whose name git would quote', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const at = { path: '' }
    // It merges main in and commits what git left it, then finds nothing to do as it is asked again.
    const leavesMarkers = async () => {
      try {
        git(at.path, 'merge', '-q', '--no-edit', 'origin/main')
      } catch {
        // It conflicts, as it should.
      }
      git(at.path, 'commit', '-q', '-am', 'Merge main')
      return {}
    }
    const [, reports] = did
    const lead = script({
      lead: [
        [{ commit: 'été.txt', message: 'Change it' }, ...(reports === undefined ? [] : [reports])],
        [{ call: 'read_pull_request', input: leavesMarkers }],
        [{ call: 'read_pull_request', input: {} }],
      ],
    })
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '')
      at.path = (yield* worktreeOf(taskId)).path
      const pushed = git(bare, 'rev-parse', 'althar/add-a-retry')
      writeFileSync(join(working, 'été.txt'), 'theirs\n')
      git(working, 'add', '.')
      git(working, 'commit', '-q', '-m', 'Theirs')
      git(working, 'push', '-q', bare, 'main')
      yield* titled(threadId, 'The lead couldn’t resolve the conflict with main, in été.txt.')
      const said = (yield* notices(threadId)).find((notice) => notice.title?.startsWith('The lead couldn’t resolve') === true)
      assert.include(said?.description ?? '', 'été.txt still has conflict markers in it.')
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), pushed)
      played(lead)
    }).pipe(Effect.provide(runtimeWith({ github }, {}, undefined, { script: lead })))
  })

  it.live('is the person’s, with why, where the lead couldn’t be asked', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      const sql = yield* SqlClient.SqlClient
      yield* sql`CREATE TRIGGER unasked BEFORE INSERT ON user_inputs WHEN NEW.body LIKE 'main has moved on%'
        BEGIN SELECT RAISE(ABORT, 'no room'); END`
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead couldn’t resolve the conflict with main, in change.txt.')
      const said = (yield* notices(threadId)).find((notice) => notice.title?.startsWith('The lead couldn’t resolve') === true)
      assert.isTrue(said?.description?.startsWith("The lead couldn't start."), said?.description ?? '')
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'failed')
      assert.deepStrictEqual(yield* asked(threadId), [])
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('waits for the person to push a merge where they said something to the lead meanwhile', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve-hold]')
      const pushed = git(bare, 'rev-parse', 'althar/add-a-retry')
      moveHostMainOn(working, bare)
      yield* mergedHere(taskId)
      // The person talks to the lead in the middle of it: the round goes on, and what the lead commits may be for that.
      yield* (yield* Sessions).send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId,
        body: 'Keep the old name too.',
        disposition: 'interrupt_and_continue',
      })
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt.')
      const said = (yield* notices(threadId)).find((notice) => notice.title === 'The lead resolved the conflict with main, in change.txt.')
      assert.strictEqual(said?.description, 'Not pushed to PR #1.')
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), pushed)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('says where it couldn’t push the merge, for the person to push it', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      moveHostMainOn(working, bare)
      // The host refuses what comes to the task's branch from here on.
      writeFileSync(join(bare, 'hooks', 'pre-receive'), '#!/bin/sh\necho "Pushes here need a review first" >&2\nexit 1\n', { mode: 0o755 })
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, but Althar couldn’t push the merge.')
      const said = (yield* notices(threadId)).find((notice) => notice.title?.endsWith('but Althar couldn’t push the merge.') === true)
      // Why, as the task's Push card says it: what the host said, in a sentence, not git's hint.
      assert.match(said?.description ?? '', /^PR #1 refused the push: Pushes here need a review first\. Push it from PR #1’s card\.$/)
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'resolved')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  // #1380's thread said in red that Althar "couldn't push the merge", where its commits only waited for Ship, as they do.
  it.live('says plainly that a merge held for Ship goes up with it, never that its push failed', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      const pushed = git(bare, 'rev-parse', 'althar/add-a-retry')
      // Its commits held for Ship from the moment its round begins, as a turn the person's word began holds them.
      const sql = yield* SqlClient.SqlClient
      yield* sql.unsafe(`CREATE TRIGGER held_for_ship AFTER INSERT ON conflict_resolutions BEGIN
        UPDATE folders SET held_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE task_id = NEW.task_id; END`)
      moveHostMainOn(working, bare)
      const title = 'The lead resolved the conflict with main, in change.txt. It goes up with Ship.'
      yield* titled(threadId, title)
      const said = (yield* notices(threadId)).filter((notice) => notice.title?.startsWith('The lead resolved') === true)
      assert.deepStrictEqual(
        said.map((notice) => [notice.title, notice.severity, notice.description]),
        [[title, 'info', undefined]],
      )
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'resolved')
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), pushed)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('asks nothing where the branch here merges cleanly, whatever the host says', () => {
    const { working, bare } = hosted()
    let heard = 0
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: () => git(bare, 'rev-parse', 'althar/add-a-retry'),
      conflictsOf: () => {
        heard += 1
        return true
      },
      checksFor: () => PASSED,
    })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      yield* until(
        Effect.sync(() => [heard]),
        ([times]) => (times ?? 0) >= 3,
      )
      assert.deepStrictEqual(yield* rounds(taskId), [])
      assert.deepStrictEqual(yield* asked(threadId), [])
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('gives the conflict to the person when they stop listening while the lead resolves it', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '[lead:resolve-wait]')
      const url = (yield* cards(projectId))[0]?.change?.url ?? ''
      moveHostMainOn(working, bare)
      yield* until(asked(threadId), (all) => all.length === 1)
      yield* (yield* Changes).stopListening(taskId, url)
      yield* titled(threadId, 'No longer following the conflict on PR #1.')
      const [round] = yield* rounds(taskId)
      assert.strictEqual(round?.state, 'failed')
      // Looked at again, a pull request no longer listened to isn't asked about.
      yield* (yield* Changes).resolveNow({ projectId })
      yield* Effect.sleep('300 millis')
      assert.strictEqual((yield* rounds(taskId)).length, 1)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('resolves what a pull request already conflicts on once its project says to', () => {
    const { working, bare } = hosted()
    let heard = 0
    const github = hostOf(
      bare,
      () => PASSED,
      () => void (heard += 1),
    )
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '[lead:resolve]', false)
      moveHostMainOn(working, bare)
      yield* until(
        Effect.sync(() => [heard]),
        ([times]) => (times ?? 0) >= 2,
      )
      assert.deepStrictEqual(yield* rounds(taskId), [])
      yield* (yield* Policies).set(projectId, { resolveConflicts: true }, (yield* Instance).personId)
      yield* (yield* Changes).resolveNow({ projectId })
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('ends its round once the person merges the pull request while its checks run', () => {
    const { working, bare } = hosted()
    let polled = 0
    const github = hostOf(bare, (sha) => {
      if (holdsMain(bare, sha)) polled += 1
      return holdsMain(bare, sha) ? RUNNING : PASSED
    })
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '[lead:resolve]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      // Its checks are heard running a while.
      yield* until(
        Effect.sync(() => [polled]),
        ([times]) => (times ?? 0) >= 2,
      )
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'checking')
      const url = (yield* cards(projectId))[0]?.change?.url ?? ''
      yield* (yield* Changes).merge(taskId, git(bare, 'rev-parse', 'althar/add-a-retry'), url)
      yield* until(rounds(taskId), (all) => all[0]?.state === 'resolved')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('ends its round once the pull request moves on past what Althar pushed', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) ? RUNNING : PASSED))
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      // Someone else pushes to its branch.
      git(working, 'fetch', '-q', bare, 'althar/add-a-retry')
      git(working, 'checkout', '-q', 'FETCH_HEAD')
      git(working, 'commit', '-q', '--allow-empty', '-m', 'From elsewhere')
      git(working, 'push', '-q', bare, 'HEAD:althar/add-a-retry')
      git(working, 'checkout', '-q', 'main')
      yield* until(rounds(taskId), (all) => all[0]?.state === 'resolved')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('leaves checks that fail after the lead committed more as failed checks always are', () => {
    const { working, bare } = hosted()
    let merged: Checks = RUNNING
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) ? merged : PASSED))
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      // More is committed on the branch here, then the checks fail.
      git((yield* worktreeOf(taskId)).path, 'commit', '-q', '--allow-empty', '-m', 'More')
      merged = FAILED
      yield* until(rounds(taskId), (all) => all[0]?.state === 'resolved')
      // The lead hears them as it always does, not as the round's to fix.
      yield* until(given(threadId), (all) => all.some((body) => body.startsWith('Checks failed')))
      assert.isFalse((yield* given(threadId)).some((body) => body.includes('commit the fix as one commit on top of the merge')))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('doesn’t ask the lead to fix checks that fail once the task is abandoned', () => {
    const { working, bare } = hosted()
    let merged: Checks = RUNNING
    const github = hostOf(bare, (sha) => (holdsMain(bare, sha) ? merged : PASSED))
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      yield* (yield* Tasks).abandon({ envelope: yield* Runtime.envelope('task.abandon', { taskId }), taskId })
      merged = FAILED
      yield* until(rounds(taskId), (all) => all[0]?.state === 'resolved')
      assert.isFalse((yield* given(threadId)).some((body) => body.includes('commit the fix as one commit on top of the merge')))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('takes it as ready once no checks have come for a while', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => [])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { taskId, threadId } = yield* opened(working, '[lead:resolve]')
      moveHostMainOn(working, bare)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt, and pushed the merge to PR #1.')
      // None yet, so far: it waits.
      yield* Effect.sleep('400 millis')
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'checking')
      // As though it had waited a few minutes.
      const before = new Date(Date.now() - 3 * 60_000).toISOString()
      yield* sql`UPDATE conflict_resolutions SET updated_at = ${before} WHERE task_id = ${taskId}`
      yield* titled(threadId, 'No checks ran on what was pushed to PR #1.')
      assert.strictEqual((yield* rounds(taskId))[0]?.state, 'resolved')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })
})
