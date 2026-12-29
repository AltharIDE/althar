import { checkFailuresIn } from '@althar/contracts'
import {
  type ChangeRequest,
  type Check,
  type CodeHost,
  type Comment,
  ConnectorFailed,
  type Repository,
  type Review,
} from '@althar/connectors'
import { vectors } from '@althar/testing/vectors'
import { Effect } from 'effect'
import { afterAll, describe, it } from 'vitest'

import { logForLead, type LogRead, queueDetailOf, readLog, unreadJobs, whyUnread } from '../../../src/connections/codeHosts/checkLogs'
import * as words from '../../../src/connections/codeHosts/pullRequestWords'
import { compareTests, shownTest, testsAnnotated, testsInLog } from '../../../src/connections/codeHosts/queueTests'
import { knownAgents, reviewerBot, trusts } from '../../../src/connections/codeHosts/reviewerBots'

/*
 * What Althar says of a pull request, its checks and its merge queue, and what it reads of the checks a queue's build
 * failed, for the Rust to say the same (apps/runtime/crates/place/tests/code_hosts.rs). Each case is a list of what is
 * asked and what is answered.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/codeHosts.json', import.meta.url))
afterAll(kept)

const says = <A>(name: string, asked: ReadonlyArray<A>, answer: (one: A) => unknown) => vector(name, asked, asked.map(answer))

const esc = '\u001b'
const REASONS = ['removed', 'checks', 'conflict', 'merged', 'other', null] satisfies ReadonlyArray<ChangeRequest['leftQueue']>
const JOBS = [[], ['test'], ['test', 'out'], ['test / linux', 'test', 'test'], ['Prüfung', 'a', 'b', 'c', 'd']]

const detail = (over: Partial<words.QueueDetail> = {}): words.QueueDetail => ({
  queueSha: null,
  failing: [],
  logs: [],
  main: null,
  ...over,
})
const DETAILS: ReadonlyArray<words.QueueDetail | null> = [
  null,
  detail(),
  detail({ queueSha: '0123456789', failing: ['test'], main: 'main says so.', logs: ['One log.', 'Another.'] }),
  detail({
    failing: ['test / linux', 'test', 'test'],
    passedOnBase: ['test'],
    onBaseToo: ['test / linux'],
    pages: [
      { name: 'test / linux', url: 'https://ci.test/1' },
      { name: 'test', url: null },
      { name: 'test', url: 'https://ci.test/3' },
    ],
    tests: ['a > b', `c \`d\`\n${esc}[31me`, 'x'.repeat(240), 'g'],
  }),
  detail({ failing: ['a', 'b'], onBaseToo: ['a', 'b'], tests: ['one > two'], testsOnBase: ['one > two'] }),
  detail({ failing: ['a', 'b'], onBaseToo: ['a'], tests: ['one', 'two'], testsOnBase: ['two', 'one'] }),
  detail({ failing: ['a', 'b'], onBaseToo: ['a', 'b'], tests: ['one', 'two'], testsOnBase: ['two'] }),
  detail({ failing: ['a', 'b', 'c'], onBaseToo: [], unconfirmed: true }),
  detail({ failing: ['a', 'b', 'c'], tests: Array.from({ length: 23 }, (_, at) => `t > ${at}`) }),
]

describe('the merge queue’s words', () => {
  it('are said to the person and the lead', () => {
    says('queued', [{ target: 'main' }, { target: null }], ({ target }) => words.queuedNote('PR #12', target ?? undefined))
    says('sendBack', ['main'], words.sendBackHint)
    says('listed', JOBS, words.listed)
    says('failingTests', [[], ['a'], ['a', 'b'], ['a', 'b', 'c'], ['a', 'b', 'c', 'd'], ['a', 'b', 'c', 'd', 'e']], words.failingTestsLine)
    const left = REASONS.flatMap((why) => DETAILS.map((one) => ({ why, detail: one })))
    const name = 'PR #12'
    says('left', left, (one) => ({
      note: words.leftQueueNote(name, one.why),
      line: words.leftQueueLine(name, one.why, one.detail),
      linked: words.leftQueueLinked(name, 'https://github.test/a/b/pull/12', one.why, one.detail),
      own: words.queueOwnFailures(one.why, one.detail),
      unclaimed: words.leftQueueUnclaimed(one.why, one.detail, 'main'),
      noted: words.leftQueueNoteForLead(name, one.why, one.detail),
      lead: words.leftQueueForLead(name, one.why, one.detail),
    }))
    const base = [
      [],
      [{ name: 'test', state: 'passed' }],
      [
        { name: 'test', state: 'passed' },
        { name: 'test', state: 'failed' },
        { name: 'out', state: 'running' },
        { name: 'a', state: 'passed' },
        { name: 'b', state: 'cancelled' },
      ],
    ] satisfies ReadonlyArray<ReadonlyArray<{ name: string; state: Check['state'] }>>
    says(
      'onBase',
      JOBS.flatMap((failing) => base.map((checks) => ({ failing, checks }))),
      ({ failing, checks }) => ({
        failing: words.failingOnBase(failing, checks),
        passing: words.passingOnBase(failing, checks),
        line: words.queueMainLine('main (0123456)', failing, checks),
      }),
    )
  })
})

const SUMS: ReadonlyArray<words.ChecksSum> = [
  words.checksOf('0123456789', []),
  words.checksOf(
    '0123456789',
    (
      [
        ['lint', 'passed', 'All good'],
        ['test', 'failed', null],
        ['deploy', 'cancelled', null],
      ] as const
    ).map(([name, state, summary]) => ({ id: name, name, state, summary, url: null })),
  ),
  words.checksOf(
    'abc',
    (
      [
        ['build', 'running'],
        ['test', 'failed'],
        ['docs', 'failed'],
      ] as const
    ).map(([name, state]) => ({ id: name, name, state, summary: null, url: null })),
  ),
]

describe('the words of its checks', () => {
  it('are said to the person and the lead', () => {
    says('checksLine', SUMS, words.checksLine)
    says(
      'counted',
      SUMS.flatMap((sum) =>
        [null, [], ['lint'], ['test'], ['deploy'], ['lint', 'missing'], ['docs', 'test']].map((required) => ({ sum, required })),
      ),
      ({ sum, required }) => {
        const { failing, failed, cancelled, optional, outcome } = checkFailuresIn(sum, required ?? undefined)
        return { failing, failed, cancelled, optional, outcome }
      },
    )
    const failed = JOBS.flatMap((failing) => [[], ['One log.', 'Another.']].map((logs) => ({ failing, logs })))
    says('failed', failed, ({ failing, logs }) => {
      const sum = { ...words.checksOf('0123456789', []), failing }
      return {
        lead: words.checksForLead(sum, 'PR #12', logs),
        alone: [0, 1, 3].map((left) => words.checksForLeadAlone(sum, 'PR #12', logs, left, 'main')),
        spent: words.checksSpentForLead(sum, 'PR #12', logs, 3),
        unsettled: words.checksUnsettledForLead('PR #12', failing),
        gone: words.checksGoneForLead('PR #12', failing),
        ended: words.unsettledLine(failing),
        stopped: words.unsettledLine(failing, 'gone'),
        unreached: words.unreachedLine(failing),
      }
    })
    says('base', SUMS, (sum) => words.baseChecksForLead(sum, 'main', ['One log.']))
  })
})

const person = (login: string, bot = false) => ({ id: login, login, bot, name: null })
const comment = (over: Partial<Comment>): Comment => ({
  id: 'c1',
  author: person('ada'),
  member: true,
  body: 'Could this be shorter?\n\nIt could.',
  at: '2026-12-01T10:00:00.000Z',
  url: null,
  threadId: null,
  path: null,
  line: null,
  ...over,
})
const COMMENTS = [
  comment({}),
  comment({ path: 'src/a.ts', author: person('codecov[bot]', true) }),
  comment({ path: 'src/a.ts', line: 12, threadId: 't1', body: '  Yes.\r\n  ' }),
  comment({ body: 'Done.\n\n<sub>From Althar’s nightly look, by Codex.</sub>\n' }),
]
const review = (verdict: Review['verdict'], body: string): Review => ({
  id: 'r1',
  author: person('grace'),
  member: true,
  verdict,
  body,
  at: '2026-12-01T10:00:00.000Z',
  url: null,
})
const REVIEWS = [review('approved', ''), review('changes_requested', 'Two things.\nBoth small.'), review('commented', ' ')]

describe('the words of what people and bots said', () => {
  it('are told the lead as theirs', () => {
    says('comments', COMMENTS, (one) => ({
      line: words.commentLine(one),
      as: words.commentLine(one, 'You'),
      lead: words.commentForLead(one, 'PR #12'),
      bot: words.botFindingLine(one),
    }))
    says('reviews', REVIEWS, (one) => ({
      line: words.reviewLine(one),
      lead: words.reviewForLead(one, 'PR #12'),
      bot: words.botFindingLine(one),
    }))
    vector(
      'findings',
      { comments: COMMENTS, reviews: REVIEWS },
      words.botFindingsForLead('CodeRabbit', 'PR #12', [...REVIEWS, ...COMMENTS]),
    )
    says(
      'quiet',
      [[], ['CodeRabbit'], ['CodeRabbit', 'Qodo']].flatMap((bots) => [0, 1, 3].map((others) => ({ bots, others }))),
      ({ bots, others }) => words.quietBotsLine(bots, others),
    )
    says('outsiders', [1, 4], words.outsidersLine)
    says(
      'signed',
      [
        { body: 'Done.\n ', by: 'Claude Code', automation: null },
        { body: 'Done.', by: null, automation: 'Morning review' },
        { body: '', by: 'Codex', automation: 'PR sweep' },
        { body: 'Done.', by: null, automation: 'Éjjeli nézet' },
      ],
      ({ body, by, automation }) => words.signed(body, by, automation),
    )
    says(
      'unsigned',
      [
        '',
        'Done.',
        'Done.\n\n<sub>From Althar.</sub>',
        '<sub>From Althar, by Codex.</sub>\n',
        'Two.\n\nLines.\n \n<sub>From Charrette, by Codex.</sub>',
        '<sub>From Althar.</sub>\nNo, really.',
      ],
      (body) => ({ from: words.fromAlthar(body), said: words.unsigned(body) }),
    )
    says(
      'files',
      [0, 1, 8, 11].map((many) => Array.from({ length: many }, (_, at) => `src/${at}.ts`)),
      (paths) => ({ eight: words.filesLine(paths), two: words.filesLine(paths, 2) }),
    )
    vector('hint', null, words.answerHint)
    says(
      'bots',
      [
        ' CodeRabbitAI[bot] ',
        'coderabbitai',
        'claude-review[bot]',
        'claude-code-coverage[bot]',
        'copilot-swe-agent[bot]',
        'google-labs-jules[bot]',
        'campaign-roomba[bot]',
        'gemini_helper[bot]',
        'renovate[bot]',
        'gpt--two[bot]',
        '[bot]',
        'ada',
      ],
      (login) => ({ name: reviewerBot(login)?.name ?? null, trusted: trusts(['CodeRabbitAI[bot]', 'ada '], login) }),
    )
    vector('agents', null, knownAgents)
  })
})

const LOG = [
  `2026-11-30T22:41:02.1Z ${esc}[31m${esc}[1m FAIL ${esc}[22m${esc}[39m ${esc}[30m${esc}[46m testing ${esc}[49m${esc}[39m tests/dates.test.ts > no hard-coded date`,
  `2026-11-30T22:41:02Z ${esc}[31m FAIL ${esc}[39m |runtime| tests/a.test.ts > reads it 12ms`,
  ' × tests/b.test.ts > counts them',
  ' ✗ tests/b.test.ts > counts them 1.5s',
  '(fail) settles the queue [3.10ms]',
  '(fail) settles it',
  '  ✘  2 [chromium] › e2e/board.spec.ts:10:3 › opens a task (1.2s)',
  '  ✘  3 e2e/board.spec.ts:10:3 › closes a task',
  ' FAIL  |runtime| tests/a.test.ts > reads it 12ms',
  ' ✓ tests/c.test.ts > passes',
  `${esc}]8;;https://ci.test${esc}\\linked${esc}]8;;\u0007 \u009b2Kcleared ${esc}[?25l${esc}(B`,
  'FAIL src/x.ts',
].join('\n')
const failure = (title: string, message: string, path = 'packages/a/tests/a.test.ts') => ({
  path,
  line: 3,
  message,
  title,
  level: 'failure',
})
const ANNOTATIONS = [
  { path: '.github', line: 8, message: 'Process completed with exit code 1.', title: '', level: 'failure' },
  { ...failure('a.test.ts > warns', 'Only that.'), level: 'warning' },
  { path: 'a', line: 1, message: 'No title or level.' },
  failure('a.test.ts > reads', `${esc}[31mAssertionError:${esc}[39m  no\n\n ❯ tests/a.test.ts:5\n    at run (x.ts:1)\n  attached   words`),
  failure('a.test.ts > reads', 'AssertionError: no\nattached words'),
  failure('a.test.ts › `reads`\u200b\n it', 'x'.repeat(2_100)),
]

describe('the tests a build failed', () => {
  it('are read from its logs and annotations', () => {
    says('tests in a log', [LOG, ''], testsInLog)
    says('tests annotated', [ANNOTATIONS, []], testsAnnotated)
    says('shown', ['a', ` a\t\`b\`\u2028c\u200d ${esc}[1mbold${esc}[0m `, `${'a'.repeat(198)}😀b`], shownTest)
    const at = (title: string, path: string | null, said: string | null) => ({ title, path, said })
    says(
      'compared',
      [
        [at('a', 'p', 's'), at('a', 'p', 's')],
        [at('a', 'p', 's'), at('b', 'p', 's')],
        [at('a', 'p', 's'), at('a', 'q', 's')],
        [at('a', 'p', 's'), at('a', 'p', 't')],
        [at('a', null, null), at('a', 'p', 's')],
        [at('a', null, null), at('b', null, null)],
      ] as const,
      ([one, other]) => compareTests(one, other),
    )
  })
})

/** What a host says of a check, by its name, for `scripted`. */
interface Said {
  readonly log?: string | null
  /** Why its log can't be read. */
  readonly refuses?: Failure
  readonly report?: string
  readonly annotations?: ReadonlyArray<ReturnType<typeof failure>>
  readonly steps?: ReadonlyArray<{ readonly name: string; readonly conclusion: string | null }>
  readonly workflow?: string
}
interface Failure {
  readonly reason: ConnectorFailed['reason']
  readonly message: string
  readonly status?: number
  readonly retryAt?: string
  readonly sizeLimit?: number
}
interface Told {
  /** The checks on each commit. */
  readonly checks: Readonly<Record<string, ReadonlyArray<Check> | Failure>>
  readonly said: Readonly<Record<string, Said>>
  readonly head: string | Failure
}

const failed = (why: Failure) => new ConnectorFailed({ product: 'github', ...why })
const isFailure = (one: unknown): one is Failure => typeof one === 'object' && one !== null && 'reason' in one

/** A host that says what it is told to, of the jobs a build ran and nothing else; and what it was asked, in order. */
const scripted = (told: Told) => {
  const asked: Array<string> = []
  const said = (check: Check, what: string): Said => {
    asked.push(`${what} ${check.id}`)
    return told.said[check.id] ?? {}
  }
  const host = {
    product: 'github',
    branchHead: () => (isFailure(told.head) ? Effect.fail(failed(told.head)) : Effect.succeed(told.head)),
    checks: (_: Repository, sha: string) => {
      const checks = told.checks[sha] ?? []
      return isFailure(checks) ? Effect.fail(failed(checks)) : Effect.succeed(checks)
    },
    checkLog: (_: Repository, check: Check) => {
      const { refuses, log } = said(check, 'log')
      return refuses === undefined ? Effect.succeed(log ?? null) : Effect.fail(failed(refuses))
    },
    checkReport: (_: Repository, check: Check) => Effect.succeed(said(check, 'report').report ?? null),
    checkAnnotations: (_: Repository, check: Check) => Effect.succeed(said(check, 'annotations').annotations ?? []),
    checkSteps: (_: Repository, check: Check) => Effect.succeed(said(check, 'steps').steps ?? null),
    checkWorkflow: (_: Repository, check: Check) => {
      const { workflow } = said(check, 'workflow')
      return Effect.succeed(workflow === undefined ? null : { path: '.github/workflows/queue.yml', text: workflow })
    },
  } as unknown as CodeHost
  return { host, asked }
}

const REPOSITORY = {
  id: '1',
  path: ['team', 'repo'],
  url: 'https://github.test/team/repo',
  defaultBranch: 'trunk',
} as unknown as Repository

const FAILURES: ReadonlyArray<Failure> = [
  { reason: 'forbidden', status: 403, message: 'No Actions permission' },
  { reason: 'unauthorized', status: 401, message: '401' },
  { reason: 'not_found', status: 404, message: '' },
  { reason: 'rate_limited', status: 429, message: 'Slow down', retryAt: '2026-12-01T10:00:00.000Z' },
  { reason: 'rate_limited', message: 'Slow down' },
  { reason: 'unreachable', message: 'timed out' },
  { reason: 'rejected', status: 400, message: 'expired' },
  { reason: 'invalid_response', message: 'no JSON' },
  { reason: 'rejected', message: 'big', sizeLimit: 52_428_800 },
  { reason: 'rejected', message: 'big', sizeLimit: 1_572_864 },
]

const check = (name: string, state: Check['state'], over: Partial<Check> = {}): Check => ({
  id: name,
  name,
  state,
  summary: null,
  url: `https://ci.test/${encodeURIComponent(name)}`,
  ...over,
})
const early = { startedAt: '2026-11-30T22:33:10Z', completedAt: '2026-11-30T22:43:00Z' }
const late = { startedAt: '2026-11-30T22:43:16Z', completedAt: '2026-11-30T22:43:20Z' }
const ROLLED_UP = [
  { name: 'Set up job', conclusion: 'success' },
  { name: 'Run echo', conclusion: 'failure' },
  { name: 'Run checkout', conclusion: 'skipped' },
  { name: 'Post Run checkout', conclusion: 'success' },
  { name: 'Complete job', conclusion: 'success' },
]
const WORKFLOW = [
  'jobs:',
  '  harness:',
  '    uses: ./.github/workflows/harness.yml',
  '  merge-queue:',
  '    name: merge queue',
  '    needs: [changes, harness]',
  '    steps:',
  '      - env:',
  "          RESULTS: ${{ join(needs.*.result, ' ') }}",
  '        run: |',
  '          echo "$RESULTS"',
  '      - uses: actions/checkout@v5',
].join('\n')
const TITLE = 'tests/dates.test.ts > no hard-coded date'

/** A queue's build that failed a suite and its roll-up, and trunk as `on` says. */
const rolled = (on: { readonly main: Check['state']; readonly said?: string; readonly queue?: Said; readonly up?: Said }): Told => ({
  head: 'trunk-01234',
  checks: {
    build: [check('ui', 'passed', early), check('harness / verify', 'failed', early), check('merge queue', 'failed', late)],
    'trunk-01234': [check('harness', on.main, early), check('merge queue', 'passed', late)],
  },
  said: {
    'harness / verify': on.queue ?? { log: 'boom', annotations: [failure(TITLE, 'one file')] },
    harness: { log: 'boom', annotations: [failure(TITLE, on.said ?? 'one file')] },
    'merge queue': on.up ?? { log: 'failure', steps: ROLLED_UP, workflow: WORKFLOW },
  },
})

const BUILDS: Readonly<Record<string, Told>> = {
  'several jobs': {
    head: 'trunk-0',
    checks: {
      build: [check('one', 'failed'), check('two', 'failed'), check('three', 'failed'), check('four', 'failed', { url: null })],
      'trunk-0': [check('one', 'failed', { id: 'trunk one' }), check('two', 'passed'), check('three', 'running')],
    },
    said: {
      one: { log: 'failure one' },
      'trunk one': { log: 'failure one' },
      two: { log: `${'earlier\n'.repeat(200)}${'x'.repeat(13_000)}${esc}[31mfailure two${esc}[39m\n\n` },
      three: { refuses: { reason: 'forbidden', status: 403, message: 'No Actions permission' } },
      four: { log: null, report: 'What it said.' },
    },
  },
  'main passes it': rolled({ main: 'passed' }),
  'main fails it too': rolled({ main: 'failed' }),
  'main fails it otherwise': rolled({ main: 'failed', said: 'another file' }),
  'main still runs it': rolled({ main: 'running' }),
  'by its log alone': rolled({ main: 'failed', queue: { log: `FAIL ${TITLE} 12ms` } }),
  'a last job that ran its own steps': rolled({
    main: 'failed',
    up: { log: 'failure', steps: ROLLED_UP.map((step) => ({ ...step, conclusion: step.name === 'Run echo' ? 'success' : 'failure' })) },
  }),
  'a last job that reads no results': rolled({
    main: 'failed',
    up: { log: 'failure', steps: ROLLED_UP, workflow: WORKFLOW.replace('needs.*.result', 'env.CHECKED') },
  }),
  'a last job that needs none that failed': rolled({
    main: 'failed',
    up: { log: 'failure', steps: ROLLED_UP, workflow: WORKFLOW.replace('[changes, harness]', 'changes') },
  }),
  'a last job that reads one result in its condition': rolled({
    main: 'failed',
    up: {
      log: 'failure',
      steps: ROLLED_UP,
      workflow: ['jobs:', '  harness: {}', '  merge queue:', '    needs: harness', '    steps:', '      - if: needs.harness.result'].join(
        '\n',
      ),
    },
  }),
  'a workflow that is no YAML': rolled({ main: 'failed', up: { log: 'failure', steps: ROLLED_UP, workflow: 'jobs: [' } }),
  'nothing failed': { head: 'trunk-0', checks: { build: [check('ui', 'passed')] }, said: {} },
  'seven jobs': {
    head: 'trunk-0',
    checks: {
      build: ['a', 'b', 'c', 'd', 'e', 'f', 'g'].map((name) => check(name, 'failed')),
      'trunk-0': ['a', 'b', 'c', 'd', 'e', 'f', 'h'].map((name) => check(name, 'failed', { id: `trunk ${name}` })),
    },
    said: { g: { log: 'the seventh' } },
  },
  'checks that can’t be read': { head: 'trunk-0', checks: { build: { reason: 'forbidden', status: 403, message: 'No' } }, said: {} },
  'a main that can’t be read': {
    head: { reason: 'rate_limited', message: 'Slow down', retryAt: '2026-12-01T10:00:00.000Z' },
    checks: { build: [check('one', 'failed')] },
    said: { one: { log: 'boom' } },
  },
}

describe('what a queue’s build failed', () => {
  it('is read with its logs, and compared with the default branch', async () => {
    for (const [name, told] of Object.entries(BUILDS)) {
      const { host, asked } = scripted(told)
      const read = await Effect.runPromise(queueDetailOf(host, REPOSITORY, 'build', null, name === 'main still runs it'))
      vector(
        `build: ${name}`,
        { told, unconfirmed: name === 'main still runs it' },
        { read, logs: asked.filter((one) => one.startsWith('log ')) },
      )
    }
    const none = scripted({ head: '', checks: {}, said: {} })
    const unread = [null, 'Build lookup denied']
    const reads = await Effect.runPromise(Effect.forEach(unread, (why) => queueDetailOf(none.host, REPOSITORY, null, why)))
    vector('build unnamed', unread, reads)
  })

  it('is said of each log', async () => {
    says('unread', FAILURES, (why) => whyUnread('GitHub', failed(why)))
    says('more jobs', [1, 2], unreadJobs)
    const logs: ReadonlyArray<Said> = [
      { log: 'The end.' },
      { log: null },
      { log: null, report: 'It said.' },
      ...FAILURES.map((refuses) => ({ refuses })),
    ]
    const reads: Array<LogRead> = []
    for (const [at, said] of logs.entries()) {
      const one = check('test', 'failed', at % 2 === 0 ? {} : { url: null })
      reads.push(await Effect.runPromise(readLog(scripted({ head: '', checks: {}, said: { test: said } }).host, REPOSITORY, one)))
    }
    vector(
      'logs',
      logs,
      reads.map((read) => ({ read, lead: logForLead(read) })),
    )
  })
})
