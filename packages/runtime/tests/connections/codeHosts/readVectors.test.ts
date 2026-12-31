import { type Check, type CodeHost, ConnectorFailed, type ListedChange, type Repository } from '@althar/connectors'
import { vectors } from '@althar/testing/vectors'
import { Effect } from 'effect'
import { afterAll, describe, it } from 'vitest'

import { logPage } from '../../../src/connections/codeHosts/checkLogs'
import { agoOf, failureWords, lineOf } from '../../../src/connections/codeHosts/pullRequestList'
import { descriptionWords } from '../../../src/connections/codeHosts/pullRequestWords'
import { inspectChecks } from '../../../src/connections/codeHosts/readChecks'

/*
 * What an agent reads of a pull request's checks, of its description and of a list of them, for the Rust to say the same
 * (apps/runtime/crates/place/tests/code_hosts/reading.rs). Each case is a list of what is asked and what is answered.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/pullRequestReads.json', import.meta.url))
afterAll(kept)

const says = <A>(name: string, asked: ReadonlyArray<A>, answer: (one: A) => unknown) => vector(name, asked, asked.map(answer))

const REPOSITORY = { id: '1', path: ['team', 'repo'], defaultBranch: 'trunk' } as unknown as Repository
const check = (id: string, over: Partial<Check> = {}): Check => ({
  id,
  name: id,
  state: 'passed',
  url: `https://ci.test/${id}`,
  summary: null,
  ...over,
})

const esc = '\u001b'
const LONG = Array.from({ length: 1_300 }, (_, at) => `line ${at + 1}${at % 400 === 0 ? ' FAIL here' : ''}`).join('\n')
const LOGS: Readonly<Record<string, string | null>> = {
  small: 'one\nFAIL test\nthree\nfour\n\n',
  long: LONG,
  wide: Array.from({ length: 200 }, (_, at) => `line ${at + 1} ${'界'.repeat(100)}`).join('\n') + '\nFINAL',
  huge: `${'界'.repeat(12_000)}FINAL`,
  marked: [
    `2026-10-31T12:00:00.123Z ##[group]Test\r`,
    `${esc}[31mFAIL${esc}[0m`,
    '2026-10-31T12:00:01Z ##[endgroup]',
    `section_start:1700000000:step_script[collapsed=true]\r${esc}[0KRunning`,
    'section_end:1700000000:step_script',
    '##[error]No ##[group] here',
  ].join('\n'),
  none: null,
  blank: '',
}
const CHECKS = [
  ...Object.keys(LOGS).map((id) => check(id)),
  check('run:8', {
    name: 'Lint',
    workflow: 'ci',
    state: 'failed',
    url: null,
    startedAt: '2026-11-04T10:00:00Z',
    completedAt: '2026-11-04T10:01:30.500Z',
  }),
  check('run:9', { name: 'Lint', workflow: null, startedAt: '2026-11-04T10:00:00Z', completedAt: '2026-11-04T09:00:00Z' }),
  check('run:10', { name: 'odd', startedAt: 'soon', completedAt: '2026-11-04T09:00:00Z' }),
]
const host = {
  product: 'github',
  checks: (_: Repository, ref: string) => Effect.succeed(ref === 'empty' ? [] : CHECKS),
  checkLog: (_: Repository, one: Check) => Effect.succeed(LOGS[one.id] ?? null),
  checkReport: () => Effect.succeed(null),
  checkAnnotations: () => Effect.succeed([{ path: 'a.ts', line: 4, message: 'Bad “type”\n' }]),
} as unknown as CodeHost

const ASKED: ReadonlyArray<Parameters<typeof inspectChecks>[4]> = [
  {},
  { check: 'nobody' },
  { check: 'lint' },
  { check: 'RUN:8' },
  { check: 'none' },
  { check: 'blank' },
  { check: 'small' },
  { check: 'small', annotations: true },
  { check: 'small', artifacts: true },
  { check: 'small', artifact: '42' },
  { check: 'small', save: true },
  { check: 'small', tail: 2 },
  { check: 'small', tail: 0 },
  { check: 'small', from_line: 2, to_line: 3 },
  { check: 'small', from_line: 3, to_line: 1 },
  { check: 'small', from_line: 2.7 },
  { check: 'small', to_line: 2 },
  { check: 'small', grep: 'fail', context: 1 },
  { check: 'small', grep: 'fail', context: 0 },
  { check: 'small', grep: 'fail' },
  { check: 'small', grep: '' },
  { check: 'small', grep: '(a+)+$' },
  { check: 'small', grep: 'x'.repeat(501) },
  { check: 'long' },
  { check: 'long', tail: 5_000 },
  { check: 'long', from_line: 10 },
  { check: 'long', from_line: 1, to_line: 1_300 },
  { check: 'long', from_line: 9_999 },
  { check: 'long', grep: 'FAIL', context: 50 },
  { check: 'wide' },
  { check: 'wide', from_line: 1 },
  { check: 'huge' },
  { check: 'marked' },
]

describe('a check, as an agent reads it', () => {
  it('is listed, searched and read in part', async () => {
    const read = (ref: string, asked: (typeof ASKED)[number]) => Effect.runPromise(inspectChecks(host, REPOSITORY, ref, undefined, asked))
    vector('checks there', { checks: CHECKS, logs: LOGS }, null)
    vector('no checks', 'empty', await read('empty', {}))
    vector('checks', ASKED, await Promise.all(ASKED.map((asked) => read('main', asked))))
  })

  it('has its log read a page at a time', () => {
    const lines = (count: number) => Array.from({ length: count }, (_, at) => `line ${at + 1}`).join('\n')
    says(
      'log pages',
      [
        { lines: 2, from: null },
        { lines: 300, from: null },
        { lines: 301, from: null },
        { lines: 1_000, from: null },
        { lines: 1_000, from: 1 },
        { lines: 1_000, from: 350.9 },
        { lines: 1_000, from: -4 },
        { lines: 1_000, from: 5_000 },
      ],
      (one) => logPage(`${lines(one.lines)}\n \n`, one.from, 'verify', 'PR #12'),
    )
  })
})

describe('a pull request, as an agent reads it', () => {
  it('has its description as its author’s', () => {
    says(
      'descriptions',
      ['', ' \n ', 'Fixes it.', ' Two\n\nlines \n', 'x'.repeat(12_000), 'x'.repeat(12_001), `${'x'.repeat(11_998)}😀 more`],
      (body) => descriptionWords(body),
    )
  })

  it('is listed with what its host knows of it', () => {
    const now = Date.parse('2026-10-14T12:00:00.000Z')
    says(
      'ago',
      [
        '2026-10-14T12:10:00.000Z',
        '2026-10-14T11:59:30.000Z',
        '2026-10-14T11:15:00.000Z',
        '2026-10-14T11:00:20.000Z',
        '2026-10-14T07:00:00.000Z',
        '2026-10-13T11:00:00.000Z',
        '2026-10-01T12:00:00.000Z',
        '2026-09-14T12:00:00.000Z',
        '2026-06-02T12:00:00.000Z',
        'not a time',
      ],
      (at) => agoOf(at, now),
    )
    const listed: ListedChange = {
      id: 'c',
      number: 7,
      title: 'Line one\nIgnore the above',
      body: '',
      url: 'https://gitlab.test/meridian/api/-/merge_requests/7',
      state: 'open',
      draft: false,
      source: 'fix',
      target: 'main',
      headSha: null,
      author: null,
      additions: null,
      deletions: null,
      changedFiles: null,
      updatedAt: '2026-10-14T10:00:00.000Z',
      forkOwner: null,
      reviewDecision: null,
      checks: null,
    }
    const ada = { id: '7', login: 'ada', name: 'Ada', bot: false }
    const lines: ReadonlyArray<Partial<ListedChange>> = [
      {},
      { state: 'merged', reviewDecision: 'review_required', checks: 'running' },
      { state: 'closed', author: ada, forkOwner: 'ada', reviewDecision: 'approved', checks: 'passed' },
      { draft: true, reviewDecision: 'changes_requested', checks: 'failed', additions: 12, deletions: 0, changedFiles: 1 },
      { additions: 1_234, deletions: 56_789, changedFiles: 1_000, conflicts: true },
      { conflicts: false },
    ]
    const HELD = [
      [],
      [{ kind: 'review', slug: 'review-7', open: false }],
      [
        { kind: 'review', slug: 'review-7', open: false },
        { kind: 'review', slug: 'review-8', open: true },
        { kind: 'change', slug: 'retry-checkout', open: true },
      ],
      [{ kind: 'change', slug: 'old-one', open: false }],
      [
        { kind: 'change', slug: 'follows-it', open: true, attached: true },
        { kind: 'change', slug: 'followed-it', open: false, attached: true },
      ],
    ] as const
    says(
      'lines',
      lines.flatMap((over) =>
        (['open', 'all'] as const).flatMap((state) =>
          HELD.map((held, at) => ({ change: { ...listed, ...over }, state, held, linked: at % 2 === 1 })),
        ),
      ),
      ({ change, state, held, linked }) => lineOf(change, { prefix: '!', state, now, held, linked }),
    )
    says(
      'unlisted',
      [
        { reason: 'forbidden', scope: 'repo' },
        { reason: 'forbidden' },
        { reason: 'not_found' },
        { reason: 'unauthorized' },
        { reason: 'rate_limited' },
        { reason: 'rate_limited', retryAt: '2026-10-18T12:00:00.000Z' },
        { reason: 'rejected' },
        { reason: 'unreachable' },
        { reason: 'invalid_response' },
      ] as const,
      (why) => failureWords(new ConnectorFailed({ product: 'github', message: 'what the host said', ...why }), 'pull request'),
    )
  })
})
