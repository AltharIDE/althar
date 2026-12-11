import { budget } from '@althar/testing'
import { ConnectorFailed } from '@althar/connectors'
import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { BUILT, BUILT_FIXED, DESCRIBED, played, type Script, script, type Turn } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { readyText, readyWordOf, waitingOn } from '@althar/contracts'

import { Errands } from '../../../src/connections/errands/errands'
import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Changes } from '../../../src/workflow/changes/changes'
import { FIX_ROUNDS } from '../../../src/workflow/changes/changeRecords'
import { Queries } from '../../../src/read/queries/queries'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { callTool, endTurn, fakeConnectors, HOST, hosted, items, onTestClock, runtime, settle, until } from '../../support/support'

import { refused, runtimeWith, connect, ask, cards, tipOf, git, arrivals, pushByHand } from '../../support/changesSupport'

/*
 * A task that ends in a pull request (docs/plans/integrations.md): when its
 * steps are done, Althar commits what the lead left, pushes the branch to
 * the code host (here, a bare repository in its place), and opens a draft
 * pull request on it (here, the fake service); then it listens. What people
 * say arrives in the thread and reaches the lead; failed checks too; a merge
 * settles the task.
 */

/** Its lead does the task, committing it, and reports it with its pull request's description. */
const did: Turn = [
  { commit: 'change.txt', message: 'Change it' },
  { call: 'finish_step', input: { summary: 'Did the task.', built: BUILT, descriptions: [{ text: DESCRIBED }] } },
]
/** Told its checks failed, it commits its `n`th fix and pushes it itself, as a lead may while the person hasn't seen the change. */
const fixes = (n: number): Turn => [
  { commit: `fixed-${n}.txt`, message: 'Fix the failing check' },
  { call: 'push_to_pull_request' },
  { call: 'finish_step', input: { summary: 'Fixed the failing check, and pushed it.', built: BUILT_FIXED } },
  { say: 'Fixed the failing check, and pushed it.' },
]
/** A lead that does the task, then fixes the failure it is told of: or would, where none should be told it. */
const fixing = () => script({ lead: [did, fixes(1)] })
/** What each of the lead's scripted turns was given, in order. */
const toldLead = (agent: Script) => agent.given.flatMap((one) => (one.role === 'lead' ? [one.prompt] : []))
/** Its lead was told its checks failed in the turn it fixed or brought them to the person, after the turn that did the task. */
const toldFailed = (agent: Script) => {
  played(agent)
  const [, failed] = toldLead(agent)
  assert.include(failed, 'Checks failed on PR #1')
}
/** Its lead did the task, and was told nothing of its checks: the fix it had for them is left. */
const toldNothing = (agent: Script) => {
  assert.deepStrictEqual(agent.wrong, [])
  assert.lengthOf(toldLead(agent), 1)
  assert.lengthOf(agent.lead, 1)
}
/** Told its checks failed, it reads main's, which fail too, and brings the failure to the person, changing nothing. */
const failsOnMain = () =>
  script({
    lead: [
      did,
      [
        { call: 'read_default_branch_checks' },
        {
          call: 'hand_checks_to_person',
          input: { why: 'Fails on main too: `test` fails in limit.test.ts', fix: 'Fixing it on main brings this one green.' },
        },
      ],
    ],
  })

/** How its pull request's checks went, as its Change card reads it, once that is heard (DEV-200). */
const checksWent = (threadId: string) =>
  until(
    Effect.flatMap(Queries, (queries) => queries.thread(threadId, { limit: 0 })).pipe(
      Effect.map(({ task }) => task.changes[0]?.checksWent),
    ),
    (went) => went !== undefined,
  )

describe('a change whose checks Althar sees through', () => {
  /** Checks for each commit, in the order the host first saw them. */
  const byCommit = (
    checksOf: (
      index: number,
    ) => ReadonlyArray<{ readonly name: string; readonly state: 'running' | 'passed' | 'failed'; readonly log?: string }>,
  ) => {
    const seen: Array<string> = []
    return (_: number, sha: string) => {
      if (!seen.includes(sha)) seen.push(sha)
      return checksOf(seen.indexOf(sha))
    }
  }
  const failing = { name: 'test', state: 'failed' as const, log: 'FAIL limit.test.ts' }
  const passing = { name: 'test', state: 'passed' as const }
  const pushRequests = (threadId: string) => Effect.map(items(threadId), (all) => all.filter((item) => item.kind === 'push_request'))
  const notices = (threadId: string) =>
    Effect.map(items(threadId), (all) => all.flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : [])))
  const fixesOn = (bare: string) =>
    git(bare, 'ls-tree', '--name-only', 'althar/add-a-retry')
      .split('\n')
      .filter((name) => name.startsWith('fixed-'))

  it.live('is under way while its checks run, and comes to the person once they pass', () => {
    const { working, bare } = hosted()
    let state: 'running' | 'passed' = 'running'
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare), checksFor: () => [{ name: 'test', state }] })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const [running] = yield* until(cards(projectId), (all) => all[0]?.step === 'checks_running')
      assert.strictEqual(running?.phase, 'running')
      assert.isNotNull(running?.change)
      state = 'passed'
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      assert.isNull(ready?.step)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('keeps a stopped task’s pull request, whose checks passed, ready to merge: and not one whose checks failed', () => {
    const { working, bare } = hosted()
    let checks: 'passed' | 'failed' = 'passed'
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare), checksFor: () => [{ name: 'test', state: checks }] })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      assert.isUndefined(ready?.mergeable)
      // Its run ended some way other than succeeded, as when Althar stopped it after its pull request opened.
      yield* sql`UPDATE runs SET state = 'suspended' WHERE task_id = ${ready?.taskId ?? ''}`
      // Its draft pull request isn't merged as it is: until it is marked ready, by hand here.
      const [draft] = yield* until(cards(projectId), (all) => all[0]?.phase === 'stopped')
      assert.isUndefined(draft?.mergeable)
      github.readyByHand(1)
      const [stopped] = yield* until(cards(projectId), (all) => all[0]?.phase === 'stopped' && all[0].mergeable === true)
      const { task } = yield* (yield* Queries).thread(stopped?.threadId ?? '', { limit: 0 })
      assert.deepStrictEqual([task.phase, task.mergeable], ['stopped', true])
      // Its checks fail: stopped, and no longer to be merged as it is.
      checks = 'failed'
      yield* until(cards(projectId), (all) => all[0]?.change?.checks?.failed === 1 && all[0].mergeable === undefined)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('hears another success at the same head after checks fail', () => {
    const { working, bare } = hosted()
    let state: 'passed' | 'failed' = 'passed'
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare), checksFor: () => [{ name: 'test', state }] })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      const taskId = ready?.taskId ?? ''
      const [before] = yield* (yield* Changes).ofTask(taskId)
      const head = before?.headSha
      yield* sql`UPDATE runs SET state = 'suspended' WHERE task_id = ${taskId}`
      state = 'failed'
      yield* until(cards(projectId), (all) => all[0]?.change?.checks?.outcome === 'failed')
      const [failedSnapshot] = yield* sql<{ id: string; snapshot: string }>`
        SELECT id, snapshot FROM external_links WHERE task_id = ${taskId} AND kind = 'change'`
      assert.isDefined(failedSnapshot)
      state = 'passed'
      yield* until(cards(projectId), (all) => all[0]?.change?.checks?.outcome === 'passed')
      const results = yield* sql<{ outcome: string }>`
        SELECT json_extract(o.payload, '$.outcome') AS outcome FROM observations o
        JOIN external_links l ON l.id = o.subject_id
        WHERE l.task_id = ${taskId} AND o.kind = 'checks' ORDER BY o.rowid`
      assert.strictEqual(results[0]?.outcome, 'passed')
      assert.include(
        results.map((one) => one.outcome),
        'failed',
      )
      assert.strictEqual(results.at(-1)?.outcome, 'passed')
      assert.lengthOf(
        results.filter((one) => one.outcome === 'passed'),
        2,
      )
      const [after] = yield* (yield* Changes).ofTask(taskId)
      assert.strictEqual(after?.headSha, head)
      const changes = yield* Changes
      const readResults = sql<{ outcome: string }>`
        SELECT json_extract(o.payload, '$.outcome') AS outcome FROM observations o
        JOIN external_links l ON l.id = o.subject_id
        WHERE l.task_id = ${taskId} AND o.kind = 'checks' ORDER BY o.rowid`
      // Several unchanged polls must not deliver another finished result.
      yield* changes.refresh(taskId)
      yield* Effect.sleep(Duration.millis(400))
      assert.deepStrictEqual(yield* readResults, results)
      // Model an observation committed before its snapshot write failed. The retry must repair the revision too.
      if (failedSnapshot === undefined) throw new Error('Missing failed snapshot')
      yield* sql`UPDATE external_links SET ${sql.update(snapshotColumns(JSON.parse(failedSnapshot.snapshot) as object))} WHERE id = ${failedSnapshot.id}`
      yield* changes.refresh(taskId)
      const repaired = yield* until(
        sql<{ snapshot: string }>`SELECT snapshot FROM external_links WHERE id = ${failedSnapshot.id}`,
        (rows) => JSON.parse(rows[0]?.snapshot ?? '{}').checks?.outcome === 'passed',
      )
      assert.strictEqual(JSON.parse(repaired[0]?.snapshot ?? '{}').checksRevision, JSON.parse(failedSnapshot.snapshot).checksRevision + 1)
      assert.deepStrictEqual(yield* readResults, results)
      state = 'failed'
      yield* until(cards(projectId), (all) => all[0]?.change?.checks?.outcome === 'failed')
      state = 'passed'
      yield* until(cards(projectId), (all) => all[0]?.change?.checks?.outcome === 'passed')
      assert.lengthOf(
        (yield* readResults).filter((one) => one.outcome === 'passed'),
        3,
      )
      // Every new finished result is also durable coordinator news, with no duplicate after snapshot recovery.
      const delivered = yield* sql<{ outcome: string }>`
        SELECT json_extract(e.payload, '$.outcome') AS outcome FROM record_events e
        JOIN external_links l ON l.id = e.aggregate_id
        WHERE l.task_id = ${taskId} AND e.type = 'external_link.news'
          AND json_extract(e.payload, '$.kind') = 'checks' ORDER BY e.sequence`
      assert.deepStrictEqual(delivered, yield* readResults)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('brings a change in a repository that has never had checks to the person at once', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare) })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      // A minute for checks to appear, as the app gives: none ever have here, so it isn't kept waiting.
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      assert.isNull(ready?.step)
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(
              ':memory:',
              {},
              { connectors: fakeConnectors({ github }), listenEvery: Duration.millis(100), checksAppear: Duration.minutes(1) },
            ),
          ),
        ),
      ),
    )
  })

  it.live('has its lead fix failing checks alone, and pushes the fix without asking the person', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: byCommit((index) => (index === 0 ? [failing] : [passing])),
    })
    github.addRepository(['meridian', 'api'])
    const agent = fixing()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && fixesOn(bare).length === 1)
      // Its lead was told what failed, and fixed it.
      toldFailed(agent)
      assert.include(toldLead(agent)[1], 'Checks failed on PR #1: test.')
      // The fix went up without the person: nothing asked of them, and their card comes once the checks pass.
      assert.lengthOf(yield* pushRequests(ready?.threadId ?? ''), 0)
      assert.strictEqual(ready?.change?.unpushed ?? 0, 0)
      // Its Change card says they passed after the one fix.
      assert.deepStrictEqual(yield* checksWent(ready?.threadId ?? ''), { pushes: 2, fixes: 1 })
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('leaves a failure of a check its host doesn’t require alone: no fix asked, and ready to accept (#1117)', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: () => [passing, { name: 'Workers Builds: althar-site', state: 'failed' }],
      rulesOf: () => ({ requiredChecks: ['test'], needs: [] }),
    })
    github.addRepository(['meridian', 'api'])
    const agent = fixing()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0]?.change?.checks?.outcome === 'failed')
      assert.isNull(ready?.step)
      assert.lengthOf(fixesOn(bare), 0)
      assert.notInclude((yield* notices(ready?.threadId ?? '')).join('\n'), 'again')
      // The thread hears them as passed, the optional failure named apart; the observation the coordinator's news reads, too.
      const [heard] = (yield* arrivals(ready?.threadId ?? '')).filter((one) => one.kind === 'checks')
      assert.deepInclude(heard, { failed: 0, failing: [], optional: ['Workers Builds: althar-site'] })
      const sql = yield* SqlClient.SqlClient
      const outcomes = yield* sql<{ outcome: string }>`
        SELECT json_extract(payload, '$.outcome') AS outcome FROM observations WHERE kind = 'checks'`
      assert.deepStrictEqual(
        outcomes.map((one) => one.outcome),
        ['passed'],
      )
      toldNothing(agent)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('starts its lead again for a failure when its session has ended', () => {
    const { working, bare } = hosted()
    let first: 'running' | 'failed' = 'running'
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: byCommit((index) => (index === 0 ? [{ ...failing, state: first }] : [passing])),
    })
    github.addRepository(['meridian', 'api'])
    const agent = fixing()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [running] = yield* until(cards(projectId), (all) => all[0]?.step === 'checks_running')
      const sessions = yield* Sessions
      yield* sessions.stop(running?.threadId ?? '')
      first = 'failed'
      yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && fixesOn(bare).length === 1)
      const sql = yield* SqlClient.SqlClient
      const started = yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${running?.threadId ?? ''}`
      assert.lengthOf(started, 2)
      toldFailed(agent)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live(
    `gives the change to the person once its checks still fail after ${FIX_ROUNDS} fixes`,
    () => {
      const { working, bare } = hosted()
      const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare), checksFor: byCommit(() => [failing]) })
      github.addRepository(['meridian', 'api'])
      const agent = script({
        lead: [
          did,
          ...Array.from({ length: FIX_ROUNDS }, (_, index) => fixes(index + 1)),
          // Out of tries, it says what it tried, and changes nothing more.
          [
            {
              call: 'hand_checks_to_person',
              input: {
                why: 'Tried three fixes to the retry limit; the test still fails.',
                fix: 'The test expects a limit the brief doesn’t give.',
              },
            },
          ],
        ],
      })
      return Effect.gen(function* () {
        yield* connect('github', HOST)
        const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
        const [given] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && fixesOn(bare).length === FIX_ROUNDS)
        const threadId = given?.threadId ?? ''
        assert.include(
          yield* until(notices(threadId), (said) => said.some((title) => title.includes('still fail after'))),
          `The checks on PR #1 still fail after ${FIX_ROUNDS} fixes.`,
        )
        // Its lead says what it tried, and tries no more: the card says why, and nothing is asked of the person to push. Until it
        // has, the card says only that they still fail.
        yield* until(notices(threadId), (said) => said.some((title) => title.startsWith('Tried three fixes')))
        const [why] = yield* until(cards(projectId), (all) => all[0]?.checksBack != null)
        assert.strictEqual(
          why?.checksBack,
          'Tried three fixes to the retry limit; the test still fails. The test expects a limit the brief doesn’t give.',
        )
        assert.strictEqual(why?.phase, 'ready')
        assert.lengthOf(yield* pushRequests(threadId), 0)
        assert.lengthOf(fixesOn(bare), FIX_ROUNDS)
        // Told of each failure as it fixed it, and only then that it was out of tries, as it brought them to the person.
        played(agent)
        const told = toldLead(agent)
        assert.lengthOf(told, FIX_ROUNDS + 2)
        for (const fixing of told.slice(1, -1)) {
          assert.include(fixing, 'Checks failed on PR #1')
          assert.notInclude(fixing, 'last of your')
        }
        assert.include(told.at(-1), `That was the last of your ${FIX_ROUNDS} tries`)
      }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
    },
    budget.large,
  )

  it.live('wakes its lead for a failure after the person has opened the task: under way, and its fix pushed without asking', () => {
    const { working, bare } = hosted()
    let first: 'running' | 'failed' = 'running'
    let second: 'running' | 'passed' = 'running'
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: byCommit((index) => (index === 0 ? [{ ...failing, state: first }] : [{ ...passing, state: second }])),
    })
    github.addRepository(['meridian', 'api'])
    const agent = fixing()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [running] = yield* until(cards(projectId), (all) => all[0]?.step === 'checks_running')
      const threadId = running?.threadId ?? ''
      // Opened by the person, it is still under way while its checks run, nothing theirs to do yet (DEV-173); its lead's session ends.
      yield* (yield* Tasks).see({ taskId: running?.taskId ?? '' })
      yield* (yield* Sessions).stop(threadId)
      yield* Effect.sleep('300 millis')
      const [seen] = yield* cards(projectId)
      assert.strictEqual(seen?.phase, 'running')
      assert.strictEqual(seen?.step, 'checks_running')
      first = 'failed'
      // The failure goes to its lead all the same, started again; its fix goes up, and the card is under way while its checks run.
      const [fixing] = yield* until(
        cards(projectId),
        (all) => all[0]?.phase === 'running' && all[0].step === 'checks_running' && fixesOn(bare).length === 1,
      )
      assert.isNull(fixing?.checksBack ?? null)
      assert.lengthOf(yield* pushRequests(threadId), 0)
      second = 'passed'
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      assert.isNull(ready?.checksBack ?? null)
      const sql = yield* SqlClient.SqlClient
      const started = yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${threadId}`
      assert.lengthOf(started, 2)
      toldFailed(agent)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('does not use an earlier turn ending to nudge the lead about a later check failure', () => {
    const { working, bare } = hosted()
    let state: 'running' | 'failed' = 'running'
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare), checksFor: () => [{ ...failing, state }] })
    github.addRepository(['meridian', 'api'])
    // The turn that actually hears the failure is interrupted, so its ending must not send a nudge either.
    const agent = script({ lead: [did, [{ end: 'cancelled' }], [{ end: 'cancelled' }]] })
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [running] = yield* until(cards(projectId), (all) => all[0]?.step === 'checks_running')
      const threadId = running!.threadId
      const sql = yield* SqlClient.SqlClient
      const turns = sql<{ id: string; state: string }>`SELECT id, state FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY rowid`
      const [original] = yield* until(turns, (all) => all[0]?.state === 'completed')
      state = 'failed'
      const [, interrupted] = yield* until(turns, (all) => all[1]?.state === 'interrupted')
      yield* settle()
      // The first turn's follow-up reaches Changes after the checks were delivered to the second turn.
      yield* endTurn({ threadId, turnId: original!.id, state: 'completed' })
      yield* settle()

      const nudges = sql`SELECT id FROM observations WHERE kind = 'checks_nudged'`
      assert.isEmpty(yield* nudges)
      // Model dispatch being refused after preparing its delivery row. The same input is then received by the retry.
      const [input] = yield* sql<{
        id: string
      }>`SELECT user_input_id AS id FROM turn_delivery_inputs WHERE delivery_id = ${interrupted!.id}`
      yield* sql.withTransaction(
        Effect.gen(function* () {
          yield* sql`DELETE FROM record_events WHERE aggregate_id = ${interrupted!.id} AND type = 'turn_delivery.prompt_sent'`
          yield* sql`UPDATE user_inputs SET state = 'queued' WHERE id = ${input!.id}`
        }),
      )
      yield* (yield* Sessions).wake(threadId)
      yield* until(turns, (all) => all[2]?.state === 'interrupted')
      yield* endTurn({ threadId, turnId: interrupted!.id, state: 'failed', errorClass: 'turn_in_progress' })
      yield* settle()
      assert.isEmpty(yield* nudges)
      toldFailed(agent)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('does not hand checks to the person on an ending from before their reminder was received', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare), checksFor: () => [failing] })
    github.addRepository(['meridian', 'api'])
    const agent = script({ lead: [did, [], [{ end: 'cancelled' }]] })
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [opened] = yield* until(cards(projectId), (all) => all[0]?.change != null)
      const threadId = opened!.threadId
      const sql = yield* SqlClient.SqlClient
      const turns = sql<{ id: string; state: string }>`SELECT id, state FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY rowid`
      const [, failed, reminder] = yield* until(turns, (all) => all[2]?.state === 'interrupted')
      yield* settle()
      // The end of the turn that caused the reminder is given again. Its agent was never given that reminder in this turn.
      yield* endTurn({ threadId, turnId: failed!.id, state: 'completed' })
      yield* settle()

      const handed = sql`SELECT id FROM observations WHERE kind = 'checks_handed'`
      assert.isEmpty(yield* handed)
      played(agent)
      assert.include(toldLead(agent)[2], 'Your turn ended')

      // The input can be committed before the observation is recorded, as if the runtime stopped between those writes.
      const nudges = sql<{ inputId: string }>`SELECT json_extract(payload, '$.inputId') AS input_id
        FROM observations WHERE kind = 'checks_nudged'`
      const originals = yield* nudges
      assert.lengthOf(originals, 1)
      assert.isString(originals[0]?.inputId)
      yield* sql`DELETE FROM observations WHERE kind = 'checks_nudged'`
      yield* endTurn({ threadId, turnId: failed!.id, state: 'completed' })
      yield* settle()
      assert.deepStrictEqual(yield* nudges, originals)
      assert.lengthOf(yield* sql`SELECT id FROM user_inputs WHERE thread_id = ${threadId} AND body LIKE 'Your turn ended%'`, 1)

      // A stale end cannot take the wait from the next ending that did hear the reminder.
      yield* endTurn({ threadId, turnId: failed!.id, state: 'completed' })
      yield* endTurn({ threadId, turnId: reminder!.id, state: 'completed' })
      yield* settle()
      assert.lengthOf(yield* handed, 1)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live(
    'asks its lead once to finish when it ends its turn on a failure with nothing done, then brings it to the person with why',
    () => {
      const { working, bare } = hosted()
      const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare), checksFor: () => [failing] })
      github.addRepository(['meridian', 'api'])
      return Effect.gen(function* () {
        yield* connect('github', HOST)
        // A lead that answers the failure, and its ask after, without a fix, a rerun or a line for the person.
        const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
        // Every card read on the way: while its lead has the failure, between its turns too, it is never the person's (DEV-173).
        const seen: Array<{ readonly phase: string; readonly failed: number; readonly why: boolean }> = []
        const read = cards(projectId).pipe(
          Effect.tap((all) =>
            Effect.sync(() =>
              seen.push({ phase: all[0]?.phase ?? '', failed: all[0]?.change?.checks?.failed ?? 0, why: all[0]?.checksBack != null }),
            ),
          ),
        )
        const [ready] = yield* until(read, (all) => all[0]?.checksBack != null)
        assert.isTrue(seen.some((one) => one.failed > 0 && !one.why))
        assert.isFalse(seen.some((one) => one.failed > 0 && !one.why && one.phase === 'ready'))
        assert.strictEqual(ready?.phase, 'ready')
        assert.strictEqual(ready?.checksBack, 'test still fails, and the lead stopped. Tell it what to do.')
        const threadId = ready?.threadId ?? ''
        assert.include(yield* notices(threadId), ready?.checksBack ?? '')
        // Asked once to finish, between.
        const sql = yield* SqlClient.SqlClient
        const asked = yield* sql<{ id: string }>`SELECT id FROM user_inputs WHERE thread_id = ${threadId} AND body LIKE 'Your turn ended%'`
        assert.lengthOf(asked, 1)
        assert.lengthOf(fixesOn(bare), 0)
      }).pipe(Effect.provide(runtimeWith({ github })))
    },
  )

  it.live('starts its lead again once when its agent goes after it is told of a failure, then brings it to the person with why', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare), checksFor: () => [failing] })
    github.addRepository(['meridian', 'api'])
    const agent = script({ lead: [did, [{ fail: 'gone' }], [{ fail: 'gone' }]] })
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      // A lead whose agent goes each time it hears of the failure, before it does anything with it.
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.checksBack != null)
      assert.strictEqual(ready?.phase, 'ready')
      assert.strictEqual(ready?.checksBack, "test still fails, and the lead's agent stopped. Tell it what to do.")
      const threadId = ready?.threadId ?? ''
      // Started again once, between, to be asked to see them through.
      const sql = yield* SqlClient.SqlClient
      const asked = yield* sql<{ id: string }>`SELECT id FROM user_inputs WHERE thread_id = ${threadId} AND body LIKE 'Your agent stopped%'`
      assert.lengthOf(asked, 1)
      const lost = yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${threadId} AND state = 'lost'`
      assert.lengthOf(lost, 2)
      assert.lengthOf(fixesOn(bare), 0)
      // Told of the failure, it went; told its agent stopped before it dealt with them, it went again.
      played(agent)
      const [, failed, stopped] = toldLead(agent)
      assert.include(failed, 'Checks failed on PR #1')
      assert.include(stopped, 'Your agent stopped')
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('leaves a fix to the person to push where the branch had commits not pushed yet when its checks failed', () => {
    const { working, bare } = hosted()
    let first: 'running' | 'failed' = 'running'
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: byCommit((index) => (index === 0 ? [{ ...failing, state: first }] : [passing])),
    })
    github.addRepository(['meridian', 'api'])
    const agent = fixing()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]', pushByHand)
      const [running] = yield* until(cards(projectId), (all) => all[0]?.step === 'checks_running')
      const threadId = running?.threadId ?? ''
      // Work committed on the branch while its checks run, not pushed: the person's to push.
      const sql = yield* SqlClient.SqlClient
      const [worktree] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${running?.taskId ?? ''}`
      git(worktree?.path ?? '', '-c', 'user.name=Test', '-c', 'user.email=test@althar.test', 'commit', '-q', '--allow-empty', '-m', 'More')
      first = 'failed'
      // The lead's fix goes to the person with it, rather than up by itself.
      const [asked] = yield* until(pushRequests(threadId), (all) => all.length === 1)
      assert.strictEqual(asked?.content.count, 2)
      assert.lengthOf(fixesOn(bare), 0)
      toldFailed(agent)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('leaves a fix to the person, saying why, where someone else pushed what failed (ADR-072)', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: byCommit((index) => (index === 0 ? [{ ...failing, state: 'running' as const }] : index === 1 ? [failing] : [passing])),
    })
    github.addRepository(['meridian', 'api'])
    const agent = fixing()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [running] = yield* until(cards(projectId), (all) => all[0]?.step === 'checks_running')
      const threadId = running?.threadId ?? ''
      // The person commits in the task's folder and pushes it themselves, outside Althar; its checks fail, and the lead is told.
      const sql = yield* SqlClient.SqlClient
      const [worktree] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${running?.taskId ?? ''}`
      const path = worktree?.path ?? ''
      git(path, '-c', 'user.name=Test', '-c', 'user.email=test@althar.test', 'commit', '-q', '--allow-empty', '-m', 'Mine')
      git(path, 'push', '-q', bare, 'HEAD:refs/heads/althar/add-a-retry')
      const theirs = git(path, 'rev-parse', 'HEAD')
      // The lead's fix waits for the person rather than going up on top of what they pushed, unseen.
      const [asked] = yield* until(pushRequests(threadId), (all) => all.length === 1)
      assert.strictEqual(asked?.content.count, 1)
      assert.lengthOf(fixesOn(bare), 0)
      assert.strictEqual(git(bare, 'rev-parse', 'althar/add-a-retry'), theirs)
      const [card] = yield* until(cards(projectId), (all) => all[0]?.change?.pushing?.held != null)
      assert.strictEqual(card?.change?.pushing?.held, 'Someone else pushed to PR #1')
      toldFailed(agent)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('stops counting a failure on a pull request Althar no longer follows', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: () => [failing],
      checksOn: (sha) => (sha === git(bare, 'rev-parse', 'main') ? [failing] : undefined),
    })
    github.addRepository(['meridian', 'api'])
    const agent = failsOnMain()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [handed] = yield* until(cards(projectId), (all) => all[0]?.checksBack != null)
      // Followed no more, as one an attached pull request replaces: its failure, open still as last seen, says nothing of the task.
      yield* (yield* Changes).stopListening(handed?.taskId ?? '', handed?.change?.url ?? '')
      const [after] = yield* until(cards(projectId), (all) => all[0]?.checksBack == null)
      assert.notStrictEqual(after?.phase, 'running')
      toldFailed(agent)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('waits for the checks on a fix only so long, however often it looks', () => {
    const { working, bare } = hosted()
    // The fix's checks never show.
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: byCommit((index) => (index === 0 ? [failing] : [])),
    })
    github.addRepository(['meridian', 'api'])
    const agent = fixing()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      yield* until(cards(projectId), (all) => all[0]?.change != null && fixesOn(bare).length === 1)
      // Looked at every 100 ms, it is the person's once the 2 s for checks to show are up.
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      assert.isNull(ready?.step)
      toldFailed(agent)
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(
              ':memory:',
              { script: agent },
              { connectors: fakeConnectors({ github }), listenEvery: Duration.millis(100), checksAppear: Duration.seconds(2) },
            ),
          ),
        ),
      ),
    )
  })

  it.live('brings a failure that is broken on main to the person with its lead’s line, changing nothing', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: () => [failing],
      // Main's latest commit fails the same check.
      checksOn: (sha) => (sha === git(bare, 'rev-parse', 'main') ? [failing, { name: 'lint', state: 'passed' }] : undefined),
    })
    github.addRepository(['meridian', 'api'])
    const agent = failsOnMain()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.checksBack != null)
      assert.strictEqual(ready?.phase, 'ready')
      assert.strictEqual(ready?.checksBack, 'Fails on main too: test fails in limit.test.ts. Fixing it on main brings this one green.')
      const threadId = ready?.threadId ?? ''
      assert.include(yield* notices(threadId), 'Fails on main too: test fails in limit.test.ts')
      assert.lengthOf(fixesOn(bare), 0)
      assert.lengthOf(yield* pushRequests(threadId), 0)
      // What it read of main.
      const lead = { role: 'lead' as const, projectId, threadId, sessionId: 'none', taskId: ready?.taskId ?? '' }
      const main = yield* callTool(lead, 'read_default_branch_checks', {})
      assert.match(
        main,
        /^The checks on main's latest commit, [0-9a-f]{7}: 1 passed, 1 failed, 0 running\.\n\n- test: failed\n- lint: passed\n\nThe end of test's log:/,
      )
      // Its line stands: the same failure isn't the lead's again.
      yield* Effect.sleep('500 millis')
      assert.strictEqual((yield* cards(projectId))[0]?.phase, 'ready')
      toldFailed(agent)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('leaves a failure to the person once they stop its lead, and wakes it again only for a new one on a new commit', () => {
    const { working, bare } = hosted()
    // The first commit's checks fail, and run again by Althar, run until the test says.
    let first: string | undefined
    let hold = true
    const github: FakeService = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: (_, sha) => {
        first ??= sha
        return sha === first && hold && github.reruns.length > 0 ? [{ ...failing, state: 'running' }] : [failing]
      },
    })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const sql = yield* SqlClient.SqlClient
      // Its checks failed, and run again: under way. The person stops its lead meanwhile.
      const [card] = yield* until(cards(projectId), (all) => all[0]?.step === 'checks_running' && github.reruns.length === 1)
      const threadId = card?.threadId ?? ''
      const taskId = card?.taskId ?? ''
      const changes = yield* Changes
      yield* (yield* Sessions).stop(threadId)
      yield* changes.leadStopped({ threadId })
      const sessionsOf = sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${threadId}`
      const before = (yield* sessionsOf).length
      // Its checks still run, nothing the person's to do yet (DEV-173); the same failure, failing again, doesn't start its lead
      // again: the person has it.
      hold = false
      yield* until(
        sql<{
          id: string
        }>`SELECT id FROM observations WHERE kind = 'checks' AND json_extract(payload, '$.outcome') = 'failed' AND json_extract(payload, '$.id') LIKE '%:again'`,
        (heard) => heard.length > 0,
      )
      // The person's, and its card says why, not only that they fail (ADR-092).
      const [stopped] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0]?.checksBack != null)
      assert.strictEqual(stopped?.checksBack, 'test still fails, and you stopped the lead. Tell it what to do.')
      yield* Effect.sleep('500 millis')
      assert.lengthOf(yield* sessionsOf, before)
      assert.strictEqual((yield* cards(projectId))[0]?.phase, 'ready')
      // The person commits and pushes: a new commit, and its failure is the lead's again, started again for it.
      const [worktree] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${taskId}`
      const path = worktree?.path ?? ''
      git(path, '-c', 'user.name=Test', '-c', 'user.email=test@althar.test', 'commit', '-q', '--allow-empty', '-m', 'Try again')
      yield* changes.push(taskId, git(path, 'rev-parse', 'HEAD'), card?.change?.url ?? '')
      yield* until(sessionsOf, (now) => now.length > before)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })
})

/*
 * What failed, said in full (ADR-041): a failed check run again once before
 * its lead is told, a check's whole log a page at a time, and the thread
 * saying when Althar can't read the checks, or when they have run too long.
 */
describe('what failed, in full', () => {
  const failing = { name: 'test', state: 'failed' as const, log: 'FAIL limit.test.ts' }
  const passing = { name: 'test', state: 'passed' as const }
  const notices = (threadId: string) =>
    Effect.map(items(threadId), (all) => all.flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : [])))
  const fixesOn = (bare: string) =>
    git(bare, 'ls-tree', '--name-only', 'althar/add-a-retry')
      .split('\n')
      .filter((name) => name.startsWith('fixed-'))
  const AGAIN = 'Running a failed check on PR #1 again.'

  it.live('runs a failed check again once, and tells its lead only if it fails again, not while the old failure still shows', () => {
    const { working, bare } = hosted()
    const first: Array<string> = []
    let after = 0
    const github: FakeService = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: (_, sha) => {
        if (first.length === 0) first.push(sha)
        if (sha !== first[0]) return [passing]
        if (github.reruns.length === 0) return [failing]
        // Run again: the old failure still shows for a reading, then it runs, then it fails again. The lead's fix passes.
        after += 1
        return after <= 1 ? [failing] : after <= 3 ? [{ ...failing, state: 'running' }] : [failing]
      },
    })
    github.addRepository(['meridian', 'api'])
    const agent = fixing()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && fixesOn(bare).length === 1)
      assert.lengthOf(github.reruns, 1)
      assert.include(yield* notices(ready?.threadId ?? ''), AGAIN)
      toldFailed(agent)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('takes a check that passes when run again as passed: its lead isn’t told', () => {
    const { working, bare } = hosted()
    const github: FakeService = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: () => (github.reruns.length === 0 ? [failing] : [passing]),
    })
    github.addRepository(['meridian', 'api'])
    const agent = fixing()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && github.reruns.length === 1)
      yield* Effect.sleep('500 millis')
      assert.lengthOf(fixesOn(bare), 0)
      assert.include(yield* notices(ready?.threadId ?? ''), AGAIN)
      toldNothing(agent)
      // Passed on its first push: a check that passed when run again was no fix.
      assert.deepStrictEqual(yield* checksWent(ready?.threadId ?? ''), { pushes: 1, fixes: 0 })
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('runs a cancelled check again once, under way meanwhile, and leaves it to the person cancelled again', () => {
    const { working, bare } = hosted()
    const github: FakeService = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: () => [passing, { name: 'lint', state: 'cancelled' }],
    })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      // Run again, it is under way until the host says how it went.
      const [running] = yield* until(cards(projectId), (all) => github.reruns.length === 1 && all[0]?.change?.checks?.outcome === 'running')
      assert.strictEqual(running?.phase, 'running')
      assert.include(yield* notices(running?.threadId ?? ''), 'Running a cancelled check on PR #1 again.')
      // Cancelled again, it is the person's, and isn't run a third time.
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0].change?.checks?.outcome === 'failed')
      yield* Effect.sleep('500 millis')
      assert.lengthOf(github.reruns, 1)
      assert.strictEqual(ready?.change?.checks?.failed, 0)
      assert.lengthOf(fixesOn(bare), 0)
      assert.deepStrictEqual(
        ready?.change?.checks?.list.map((check) => check.state),
        ['passed', 'cancelled'],
      )
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  /**
   * A merge queue's gate that waits on `harness`, whose job was cancelled: it fails, and fails again when Althar runs it again at
   * once, `harness` still cancelled. Its lead runs `harness` again, which passes, at `harnessFrom`; nothing runs the gate again but
   * Althar. With `late`, a job never in trouble passes after the gate failed; with `unrelated`, `lint` fails beside it and passes
   * once run again, `harness` still cancelled; with `held`, `harness`'s and the gate's runs again run for as long as it names them.
   */
  const gated = (
    bare: string,
    how: {
      readonly harnessFrom?: string
      readonly late?: boolean
      readonly unrelated?: boolean
      readonly held?: ReadonlySet<'harness' | 'gate'>
    } = {},
  ) => {
    const running = (which: 'harness' | 'gate') => how.held?.has(which) === true
    const github: FakeService = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: () => {
        const order = rerunsOf(github)
        const harnessAgain = order.indexOf('harness')
        const gateAgain = order.lastIndexOf('gate')
        const harness =
          harnessAgain < 0
            ? { name: 'harness', state: 'cancelled' as const, startedAt: '2026-11-30T08:30:00Z', completedAt: '2026-11-30T08:45:00Z' }
            : running('harness')
              ? { name: 'harness', state: 'running' as const, startedAt: how.harnessFrom ?? '2026-11-30T09:05:00Z' }
              : {
                  name: 'harness',
                  state: 'passed' as const,
                  startedAt: how.harnessFrom ?? '2026-11-30T09:05:00Z',
                  completedAt: '2026-11-30T09:19:00Z',
                }
        const gate =
          harnessAgain >= 0 && gateAgain > harnessAgain
            ? running('gate')
              ? { name: 'merge queue', state: 'running' as const, startedAt: '2026-11-30T09:30:00Z' }
              : { name: 'merge queue', state: 'passed' as const, startedAt: '2026-11-30T09:30:00Z', completedAt: '2026-11-30T09:31:00Z' }
            : {
                name: 'merge queue',
                state: 'failed' as const,
                log: '#1: harness failed to complete successfully: cancelled',
                startedAt: gateAgain < 0 ? '2026-11-30T08:40:00Z' : '2026-11-30T08:52:00Z',
                completedAt: gateAgain < 0 ? '2026-11-30T08:50:00Z' : '2026-11-30T08:55:00Z',
              }
        const late = { name: 'docs', state: 'passed' as const, startedAt: '2026-11-30T08:58:00Z', completedAt: '2026-11-30T09:00:00Z' }
        const lint = order.includes('lint')
          ? { name: 'lint', state: 'passed' as const, startedAt: '2026-11-30T08:51:00Z', completedAt: '2026-11-30T08:58:00Z' }
          : { name: 'lint', state: 'failed' as const, startedAt: '2026-11-30T08:30:00Z', completedAt: '2026-11-30T08:40:00Z' }
        return how.late === true ? [harness, gate, late] : how.unrelated === true ? [harness, gate, lint] : [harness, gate]
      },
    })
    github.addRepository(['meridian', 'api'])
    return github
  }
  const rerunsOf = (github: FakeService) =>
    github.reruns.map((one) => (one.endsWith('-0') ? 'harness' : one.endsWith('-1') ? 'gate' : 'lint'))
  const GATE_AGAIN = 'Running merge queue on PR #1 again: it failed before the checks it waits on passed.'

  it.live.each([
    { case: 'once it has failed', how: {} },
    // Its lead ran `harness` again as the gate's run again was still ending: it ended after the gate failed.
    { case: 'overlapping the gate’s attempt', how: { harnessFrom: '2026-11-30T08:53:00Z' } },
    // A job that only started late, never in trouble, isn't one the gate waited on: it doesn't spend the gate's run again.
    { case: 'after an unrelated job passed late', how: { late: true } },
    // `lint` failed beside it and passed when run again, `harness` still cancelled: the gate would fail again, so it waits for
    // `harness`, and runs again once that passes.
    { case: 'after an unrelated check recovered first', how: { unrelated: true } },
  ])('runs a gate that failed on a cancelled check again once that check passes on its lead’s rerun, and clears: $case', ({ how }) => {
    const { working, bare } = hosted()
    const github = gated(bare, how)
    const agent = script({ lead: [did, [{ call: 'rerun_check', input: { check: 'harness' } }]] })
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      const [cleared] = yield* until(cards(projectId), (all) => all[0]?.change?.checks?.outcome === 'passed')
      // The gate ran again at once, then its lead ran `harness` again, then Althar the gate, once it saw `harness` pass.
      assert.deepStrictEqual(rerunsOf(github), how.unrelated === true ? ['gate', 'lint', 'harness', 'gate'] : ['gate', 'harness', 'gate'])
      assert.include(yield* notices(cleared?.threadId ?? ''), GATE_AGAIN)
      assert.notStrictEqual(cleared?.step, 'checks')
      // Told once, of the failure before `harness` ran again: never of the gate's that followed it.
      played(agent)
      assert.lengthOf(toldLead(agent), 2)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  /** How long checks may run, on the test's clock, before Althar gives them up as stuck: only ever reached as the test moves it. */
  const STUCK = Duration.minutes(1)
  /** The runtime, with checks given up on as stuck after `STUCK`. */
  const stuckAfter = (github: FakeService, agent: Script) =>
    Queries.layer.pipe(
      Layer.provideMerge(
        runtime(
          ':memory:',
          { script: agent },
          { connectors: fakeConnectors({ github }), listenEvery: Duration.millis(100), checksStuck: STUCK },
        ),
      ),
    )
  /** Its thread, once its lead has run `harness` again, as Althar hears it: from then, that attempt is timed. */
  const harnessAgain = (projectId: string) =>
    Effect.gen(function* () {
      const [card] = yield* until(cards(projectId), (all) => all[0] !== undefined)
      const threadId = card?.threadId ?? ''
      yield* until(notices(threadId), (said) => said.includes('Running a check on PR #1 again.'))
      return threadId
    })

  it.effect('runs the gate again long after its head’s checks first ran, under way and not stuck, as long as that attempt is', () => {
    const { working, bare } = hosted()
    // `harness` run again, then the gate, each run until the test says: just over half of how long checks may, on its clock.
    const held = new Set(['harness', 'gate'] as const)
    const github = gated(bare, { held })
    const agent = script({ lead: [did, [{ call: 'rerun_check', input: { check: 'harness' } }]] })
    const half = Duration.seconds(31)
    return onTestClock(
      Effect.gen(function* () {
        yield* connect('github', HOST)
        const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
        const threadId = yield* harnessAgain(projectId)
        yield* TestClock.adjust(half)
        held.delete('harness')
        yield* until(notices(threadId), (said) => said.includes(GATE_AGAIN))
        // The gate's attempt is past how long checks may run from when its head's first did: under way all the same.
        yield* TestClock.adjust(half)
        const [retrying] = yield* cards(projectId)
        assert.deepStrictEqual([retrying?.phase, retrying?.step], ['running', 'checks_running'])
        held.delete('gate')
        yield* until(cards(projectId), (all) => all[0]?.change?.checks?.outcome === 'passed')
        assert.isFalse((yield* notices(threadId)).some((title) => title.includes('still running')))
        played(agent)
      }).pipe(Effect.provide(stuckAfter(github, agent))),
    )
  })

  it.effect('runs the gate again after an earlier attempt was given up on as stuck, under way and timed afresh', () => {
    const { working, bare } = hosted()
    // `harness` run again runs longer than checks may: Althar gives them up as stuck. It passes then, and the gate runs again.
    const held = new Set(['harness', 'gate'] as const)
    const github = gated(bare, { held })
    const agent = script({ lead: [did, [{ call: 'rerun_check', input: { check: 'harness' } }]] })
    return onTestClock(
      Effect.gen(function* () {
        yield* connect('github', HOST)
        const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
        const threadId = yield* harnessAgain(projectId)
        yield* TestClock.adjust(STUCK)
        yield* until(notices(threadId), (said) => said.some((title) => title.includes('still running')))
        held.delete('harness')
        // Read once Althar has said it runs the gate again: under way, that attempt timed from then, not from its head's first.
        yield* until(notices(threadId), (said) => said.includes(GATE_AGAIN))
        const [retrying] = yield* cards(projectId)
        assert.deepStrictEqual([retrying?.phase, retrying?.step], ['running', 'checks_running'])
        assert.deepStrictEqual(rerunsOf(github), ['gate', 'harness', 'gate'])
        held.delete('gate')
        yield* until(cards(projectId), (all) => all[0]?.change?.checks?.outcome === 'passed')
        // Given up on once, the attempt before: never the gate's run again.
        assert.lengthOf(
          (yield* notices(threadId)).filter((title) => title.includes('still running')),
          1,
        )
        played(agent)
      }).pipe(Effect.provide(stuckAfter(github, agent))),
    )
  })

  it.live.each([
    { required: ['test'], reruns: 0 },
    { required: ['test', 'lint'], reruns: 1 },
  ])('runs a cancelled check again only where its host requires it: $required, $reruns', ({ required, reruns }) => {
    const { working, bare } = hosted()
    const github: FakeService = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: () => [passing, { name: 'lint', state: 'cancelled' }],
      rulesOf: () => ({ requiredChecks: required, needs: [] }),
    })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && github.reruns.length === reruns)
      yield* Effect.sleep('500 millis')
      assert.lengthOf(github.reruns, reruns)
      const said = (yield* notices(ready?.threadId ?? '')).join('\n')
      if (reruns === 0) assert.notInclude(said, 'cancelled check')
      else assert.include(said, 'Running a cancelled check on PR #1 again.')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('hears a required check that fails on a head where only an optional one had failed before it reported', () => {
    const { working, bare } = hosted()
    const optional = { name: 'preview', state: 'failed' as const }
    const first: Array<string> = []
    let reads = 0
    const github: FakeService = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: (_, sha) => {
        if (first.length === 0) first.push(sha)
        if (sha !== first[0]) return [passing, optional]
        // The optional build fails first; the required test reports, failed, a few reads later, on the same head.
        reads += 1
        return reads <= 2 ? [optional] : [failing, optional]
      },
      rulesOf: () => ({ requiredChecks: ['test'], needs: [] }),
    })
    github.addRepository(['meridian', 'api'])
    const agent = fixing()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan]')
      // The required failure is run again once, then its lead fixes it; the optional one is never run again.
      yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && fixesOn(bare).length === 1)
      assert.isAtLeast(reads, 3)
      assert.isFalse(github.reruns.some((one) => JSON.stringify(one).includes('preview')))
      toldFailed(agent)
    }).pipe(Effect.provide(runtimeWith({ github, script: agent })))
  })

  it.live('gives its lead a check’s whole log, a page at a time', () => {
    const { working, bare } = hosted()
    const log = Array.from({ length: 700 }, (_, index) => `line ${index + 1}`).join('\n')
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksFor: () => [
        { name: 'test', state: 'running', log },
        { name: 'verify', state: 'failed', log: refused },
        {
          name: 'busy',
          state: 'failed',
          log: new ConnectorFailed({ product: 'github', reason: 'unreachable', message: 'The service did not answer in time' }),
        },
        { name: 'ci/circleci', state: 'failed', url: 'https://circleci.com/gh/meridian/api/7' },
      ],
    })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const [card] = yield* until(cards(projectId), (all) => all[0]?.change != null)
      const lead = { role: 'lead' as const, projectId, threadId: card?.threadId ?? '', sessionId: 'none', taskId: card?.taskId ?? '' }
      const listed = yield* callTool(lead, 'read_checks', {})
      assert.include(listed, 'test')
      assert.include(listed, 'running')
      assert.include(listed, 'Checks on ' + tipOf(bare)())
      assert.include(yield* callTool(lead, 'read_checks', { ref: 'main' }), 'Checks on main')
      assert.include(yield* callTool(lead, 'read_checks', { ref: 'a'.repeat(40) }), 'Checks on ' + 'a'.repeat(40))
      assert.include(yield* callTool(lead, 'read_checks', { pull_request: 'other#9' }), 'Name one of those')
      assert.notInclude(yield* callTool(lead, 'read_checks', { tail: 'wrong' }), 'Checks on')
      assert.include(yield* callTool(lead, 'read_checks', { check: 'test', save: true }), 'Saved full cleaned log: .althar/ci/')
      const searched = yield* callTool(lead, 'read_checks', { check: 'test', grep: 'line 349', context: 0 })
      assert.include(searched, '349: line 349')
      assert.notInclude(searched, '348: line 348')
      assert.include(yield* callTool(lead, 'read_checks', { check: 'ci/circleci' }), 'keeps no log')
      const last = yield* callTool(lead, 'read_check_log', { check: 'test' })
      assert.match(last, /^Lines 401 to 700 of 700 of test's log on PR #1; from_line 101 reads the page before:\n```\nline 401\n/)
      assert.match(last, /line 700\n```$/)
      const firstPage = yield* callTool(lead, 'read_check_log', { check: 'Test', from_line: 1 })
      assert.match(firstPage, /^Lines 1 to 300 of 700 of test's log on PR #1; from_line 301 reads on:\n```\nline 1\n/)
      assert.include(
        yield* callTool(lead, 'read_check_log', { check: 'lint' }),
        'PR #1 has no check called "lint". Its checks: test, verify, busy, ci/circleci.',
      )
      // A log its host won't give says why, in plain words; one it keeps none of, where to see the check instead.
      assert.include(
        yield* callTool(lead, 'read_check_log', { check: 'verify' }),
        "Althar couldn't read verify's log: GitHub refused (403): Resource not accessible by integration. Its sign-in may not be allowed to read logs. Reading it again with read_check_log would fail the same way",
      )
      assert.include(
        yield* callTool(lead, 'read_check_log', { check: 'busy' }),
        "Althar couldn't read busy's log: GitHub didn't answer: The service did not answer in time. read_check_log may read it in a while.",
      )
      assert.strictEqual(
        yield* callTool(lead, 'read_check_log', { check: 'ci/circleci' }),
        "PR #1: Althar couldn't read ci/circleci's log: GitHub keeps no log of it that Althar can read. Its page: https://circleci.com/gh/meridian/api/7",
      )
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('reads the merge-queue build by pull-request number through its check tools', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({
      pushUrl: () => bare,
      headOf: tipOf(bare),
      checksOn: (sha) =>
        sha === 'group-sha'
          ? [
              { name: 'queue-test', state: 'failed', log: 'line 1\nFAIL queue', url: 'https://example.com/queue/1' },
              { name: 'queue-lint', state: 'passed', log: 'ok' },
            ]
          : undefined,
    })
    github.addRepository(['meridian', 'api'])
    github.mergeQueue()
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const [card] = yield* until(cards(projectId), (all) => all[0]?.change != null)
      const lead = { role: 'lead' as const, projectId, threadId: card?.threadId ?? '', sessionId: 'none', taskId: card?.taskId ?? '' }
      // Before any build, its head reads instead; with queue: true and none named, it says so.
      assert.include(yield* callTool(lead, 'read_checks', { queue: true }), 'has no merge-queue build to read')
      github.queueCommit(1, 'group-sha')
      // read_checks queue: by number, lists the build's jobs; with a name, reads its tail.
      const listed = yield* callTool(lead, 'read_checks', { pull_request: 1, queue: true })
      assert.include(listed, 'Checks on group-sha')
      assert.include(listed, 'queue-test')
      assert.include(listed, 'failed')
      assert.include(listed, 'https://example.com/queue/1')
      const tail = yield* callTool(lead, 'read_checks', { pull_request: 1, queue: true, check: 'queue-test', grep: 'FAIL', context: 0 })
      assert.include(tail, 'FAIL queue')
      // read_check_log queue: reads a page of the build's job log, as the head's tools do.
      assert.match(
        yield* callTool(lead, 'read_check_log', { check: 'queue-test', queue: true }),
        /^Lines 1 to 2 of 2 of queue-test's log on PR #1's merge-queue build:\n```\n[\s\S]*FAIL queue\n```$/,
      )
      assert.include(
        yield* callTool(lead, 'read_check_log', { check: 'head-only', queue: true }),
        'merge-queue build has no check called "head-only"',
      )
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('makes a change the person’s when its checks run too long, and says so', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare), checksFor: () => [{ name: 'test', state: 'running' }] })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      const said = yield* until(notices(ready?.threadId ?? ''), (all) => all.some((title) => title.includes('still running after')))
      assert.isTrue(said.some((title) => /^The checks on PR #1 are still running after (a minute|\d+ minutes)\.$/.test(title)))
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(
              ':memory:',
              {},
              { connectors: fakeConnectors({ github }), listenEvery: Duration.millis(100), checksStuck: Duration.millis(300) },
            ),
          ),
        ),
      ),
    )
  })

  it.live('is under way, never the person’s, when its checks run too long while Althar carries the merge they asked for', () => {
    // #1381: its checks ran long, so it came to the person, while Merge when checks pass waited on them: in Needs you as
    // "Checks running · Merges once checks pass", with nothing there to do.
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare), checksFor: () => [{ name: 'test', state: 'running' }] })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      // Given up on as running too long, and nothing asked: the person's, asked to look at them, never told they run. Read once
      // the thread says so: as its pull request opens, before Althar reads its checks, it is ready too, as in a repository that
      // has never had any.
      const [opened] = yield* until(cards(projectId), (all) => all[0]?.change != null)
      yield* until(notices(opened?.threadId ?? ''), (said) => said.some((title) => title.includes('still running after')))
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      assert.strictEqual(readyWordOf({ ...ready!, change: ready!.change }), readyText.checksStuck)
      assert.lengthOf(waitingOn([ready!], []).ready, 1)
      yield* (yield* Errands).keepPressed(projectId, ready!.threadId, 'merge-when-green', 'Merge when checks pass', [
        {
          key: 'merge',
          tool: 'merge_pull_request',
          taskId: ready!.taskId,
          target: `task:${ready!.slug}`,
          request: {},
          waits: [{ kind: 'task_pull_request', target: ready!.slug }],
        },
      ])
      const [carried] = yield* until(cards(projectId), (all) => all[0]?.phase === 'running')
      assert.strictEqual(carried?.step, 'checks_running')
      assert.include(carried?.errands ?? [], 'Merges once checks pass')
      assert.lengthOf(waitingOn([carried!], []).ready, 0)
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(
              ':memory:',
              {},
              { connectors: fakeConnectors({ github }), listenEvery: Duration.millis(100), checksStuck: Duration.millis(300) },
            ),
          ),
        ),
      ),
    )
  })

  it.live('says when it can’t read the checks, and hears the rest all the same', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare, headOf: tipOf(bare) })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]')
      const [card] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      github.failNext('checks', 'forbidden')
      github.commentAs(1, 'dana', 'Looks good.')
      const threadId = card?.threadId ?? ''
      yield* until(arrivals(threadId), (all) => all.some((one) => one.kind === 'comment'))
      assert.isTrue((yield* notices(threadId)).some((title) => title === "Can't read the checks on PR #1."))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })
})
