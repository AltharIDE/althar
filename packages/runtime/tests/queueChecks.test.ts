import { type CodeHost, ConnectorFailed } from '@althar/connectors'
import { makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { queueDetailOf, testsInLog } from '../src/checkLogs'
import { leftQueueForLead, leftQueueLine, leftQueueLinked, leftQueueUnclaimed, queueOwnFailures } from '../src/pullRequestWords'

describe('the queue build, not the pull request head', () => {
  it.effect('reads two failed jobs’ logs, its own first, bounded, with each page or why unread, and counts the rest', () =>
    Effect.gen(function* () {
      const host = makeFakeService({
        checksOn: (sha) =>
          sha === 'build'
            ? [
                { name: 'one', state: 'failed', url: 'https://ci.test/1', log: 'failure one' },
                { name: 'two', state: 'failed', url: 'https://ci.test/2', log: `${'earlier\n'.repeat(200)}failure two` },
                {
                  name: 'three',
                  state: 'failed',
                  url: 'https://ci.test/3',
                  log: new ConnectorFailed({ product: 'github', reason: 'forbidden', status: 403, message: 'No Actions permission' }),
                },
                { name: 'four', state: 'failed', url: 'https://ci.test/4', log: 'failure four' },
              ]
            : sha === 'trunk-0'
              ? [
                  { name: 'one', state: 'failed' },
                  { name: 'two', state: 'passed' },
                  { name: 'three', state: 'running' },
                ]
              : undefined,
      })
      const repo = host.addRepository(['team', 'repo'], 'trunk')
      const detail = yield* queueDetailOf(host, repo, 'build')
      assert.deepStrictEqual(detail.failing, ['one', 'two', 'three', 'four'])
      // The job trunk passes names the pull request; then one trunk hasn't reported on. One trunk fails too comes last.
      assert.deepStrictEqual(
        detail.jobs?.map((job) => job.name),
        ['two', 'three'],
      )
      assert.lengthOf(detail.logs, 3)
      assert.include(detail.logs[0], 'failure two')
      assert.include(detail.logs[0], 'https://ci.test/2')
      assert.isAtMost((detail.jobs?.[0]?.tail ?? '').split('\n').length, 150)
      assert.include(detail.logs[1], '403')
      assert.include(detail.logs[1], 'No Actions permission')
      assert.include(detail.logs[1], 'https://ci.test/3')
      assert.strictEqual(detail.logs[2], "2 more jobs failed, whose logs aren't given here: read_check_log (queue: true) reads one.")
      assert.include(detail.main, 'The same jobs also fail on trunk (trunk-0): one. Their failure causes may differ.')
      assert.include(detail.main, 'two passes on trunk')
      assert.include(detail.main, "hasn't reported on three, four yet")
    }),
  )

  it.effect('names the failed jobs and tests of a merge-group run like #1327’s, its log’s colours aside, and whose they are', () =>
    Effect.gen(function* () {
      const esc = '\u001b'
      const test = 'tests/dates.test.ts > no test or fixture depends on a hard-coded future date'
      // As GitHub Actions gave it: timestamped, coloured lines, the failure's annotation titled by its test.
      const log = [
        `2026-11-30T22:41:02.1234567Z ${esc}[31m${esc}[1m FAIL ${esc}[22m${esc}[39m ${esc}[30m${esc}[46m testing ${esc}[49m${esc}[39m ${test}`,
        `2026-11-30T22:41:02.2234567Z ${esc}[31mAssertionError: expected [ Array(1) ] to deeply equal []${esc}[39m`,
        `2026-11-30T22:41:03.0000000Z ${esc}[2m Test Files ${esc}[22m ${esc}[1m${esc}[31m1 failed${esc}[39m${esc}[22m`,
        '2026-11-30T22:41:03.1000000Z ##[error]Process completed with exit code 1.',
      ].join('\n')
      const verify = {
        name: 'harness / verify (packages)',
        state: 'failed' as const,
        url: 'https://github.com/AltharIDE/althar/actions/runs/46528204081/job/142235137102',
        log,
      }
      const annotations = [
        { path: '.github', line: 867, message: 'Process completed with exit code 1.', title: '', level: 'failure' },
        { path: 'packages/testing/tests/dates.test.ts', line: 57, message: 'AssertionError', title: test, level: 'failure' },
        { path: 'packages/testing/tests/dates.test.ts', line: 57, message: 'AssertionError', title: test, level: 'failure' },
      ]
      const rollUp = { name: 'merge queue', state: 'failed' as const, log: 'One of the jobs failed.' }
      // main as it stood: its post-merge run names the same job harness (packages), and the queue's roll-up passed there.
      const run = (main: 'passed' | 'failed') => {
        const fake = makeFakeService({
          checksOn: (sha) =>
            sha === '9103cf7'
              ? [{ name: 'harness / ui', state: 'passed' }, verify, rollUp]
              : sha === 'main-0'
                ? [
                    { name: 'harness (packages)', state: main },
                    { name: 'harness / verify (packages)', state: 'passed' },
                    { name: 'merge queue', state: 'passed' },
                  ]
                : undefined,
        })
        const repository = fake.addRepository(['AltharIDE', 'althar'])
        // GitHub's annotations of the job, as its runner left them, and when each ran: the roll-up only once the rest were done.
        const host: CodeHost = {
          ...fake,
          checks: (on, sha, ask) =>
            Effect.map(fake.checks(on, sha, ask), (checks) =>
              checks.map((check) =>
                check.name === 'merge queue'
                  ? { ...check, startedAt: '2026-11-30T22:43:10Z', completedAt: '2026-11-30T22:43:20Z' }
                  : { ...check, startedAt: '2026-11-30T22:33:10Z', completedAt: '2026-11-30T22:43:00Z' },
              ),
            ),
          checkAnnotations: (_repository, check) =>
            Effect.succeed(
              check.name === verify.name || (check.name === 'harness (packages)' && check.state === 'failed') ? annotations : [],
            ),
        }
        return queueDetailOf(host, repository, '9103cf7')
      }
      const detail = yield* run('passed')
      assert.deepStrictEqual(detail.failing, ['harness / verify (packages)', 'merge queue'])
      assert.deepStrictEqual(detail.tests, [test])
      assert.notInclude(detail.jobs?.[0]?.tail ?? '', esc)
      // Its log alone names the same test, colours and all.
      assert.deepStrictEqual(testsInLog(log), [test])
      // The person's line names both jobs and the test. Where main passes the job, the test is the change's: its lead is asked
      // to fix that job, never the roll-up, which failed only for it.
      assert.strictEqual(
        leftQueueLine('#1327', 'checks', detail),
        `The merge queue took #1327 out: harness / verify (packages) and merge queue failed. Failing test: ${test}.`,
      )
      assert.deepStrictEqual(queueOwnFailures('checks', detail), ['harness / verify (packages)'])
      assert.include(leftQueueForLead('#1327', 'checks', detail), `Failing tests: ${test}.`)
      assert.deepStrictEqual(
        leftQueueLinked('#1327', 'https://github.com/AltharIDE/althar/pull/1327', 'checks', detail).links.map((link) => link.label),
        ['#1327', 'harness / verify (packages)'],
      )
      // As it was: main fails the same test, under its own job's name. It isn't the change's: nobody is asked to fix it, the
      // roll-up included, and the person hears the test fails on main too.
      const onMain = yield* run('failed')
      assert.deepStrictEqual(onMain.testsOnBase, [test])
      assert.deepStrictEqual(onMain.onBaseToo, ['harness / verify (packages)', 'merge queue'])
      assert.deepStrictEqual(queueOwnFailures('checks', onMain), [])
      assert.strictEqual(
        leftQueueUnclaimed('checks', onMain, 'main'),
        'Its lead wasn’t asked to fix anything: its failing test fails on main too. Put it back in the queue when you want, or ask its lead to look.',
      )
      assert.include(onMain.main, `${test} fails on main's latest commit too.`)
    }),
  )

  it.effect('finds failing tests in a log where its job left no annotations', () =>
    Effect.sync(() => {
      const esc = '\u001b'
      assert.deepStrictEqual(
        testsInLog(
          [
            `2026-11-30T22:41:02Z ${esc}[31m FAIL ${esc}[39m |runtime| tests/a.test.ts > reads it 12ms`,
            ' × tests/b.test.ts > counts them',
            '(fail) settles the queue [3.10ms]',
            '  ✘  2 [chromium] › e2e/board.spec.ts:10:3 › opens a task (1.2s)',
            ' FAIL  |runtime| tests/a.test.ts > reads it 12ms',
            ' ✓ tests/c.test.ts > passes',
          ].join('\n'),
        ),
        ['tests/a.test.ts > reads it', 'tests/b.test.ts > counts them', 'settles the queue', 'e2e/board.spec.ts:10:3 › opens a task'],
      )
    }),
  )

  it.effect('reports exact lookup failures, never turning an unreadable default branch into no checks', () =>
    Effect.gen(function* () {
      const host = makeFakeService({ checksOn: () => [{ name: 'test', state: 'failed', log: 'boom' }] })
      const repo = host.addRepository(['team', 'repo'])
      host.failNext('checks', 'forbidden', undefined, 403)
      const unread = yield* queueDetailOf(host, repo, 'build')
      assert.include(unread.logs.join('\n'), '403')
      assert.include(unread.logs.join('\n'), "Couldn't read the queue build's checks")
      host.failNext('branchHead', 'unreachable')
      const main = yield* queueDetailOf(host, repo, 'build')
      assert.include(main.main, "Couldn't compare with main's latest commit")
      assert.notInclude(main.main, 'No checks')
      const missing = yield* queueDetailOf(host, repo, null, 'Build lookup denied: Actions permission')
      assert.include(missing.logs.join('\n'), 'Build lookup denied: Actions permission')
    }),
  )
})
