import type { Scenario } from '../src/index'
import { goesOn, looked, MADE, onHost, reports, stillSays, tells, under } from './finishing'
import { folders as hosted } from './pushes'
import type { Step } from './turns'

const waits = (
  reason: string,
  conditions: ReadonlyArray<Readonly<Record<string, unknown>>>,
  more: Readonly<Record<string, unknown>> = {},
) => ({ call: 'wait_for', input: { reason, conditions, ...more } }) as const
const refused = (...given: Parameters<typeof waits>) => ({ ...waits(...given), refused: true }) as const

const time = (at: string) => ({ kind: 'time', at: `2026-12-01T${at}.000Z` })
const pull = (number: number, until: string) => ({ kind: 'pull_request', repository: 'api', number, until })
const checks = (ref: string, until: string) => ({ kind: 'checks', repository: ' kestrel/API ', ref, until })

/** A turn whose step ends with nothing to build. */
const ends = [reports({ summary: 'It is out.' }), { say: 'Done.' }] as const

const path = ['kestrel', 'api']
const opens = (title: string) => ({ act: 'open', path, title, author: 'sam' }) as const
const stands = (number: number, state: 'running' | 'passed' | 'failed') =>
  ({ act: 'checks', number, checks: [{ name: 'build', state }] }) as const

/** Its host is out of reach the next time a pull request is read. */
const away = { act: 'fail', method: 'change', reason: 'unreachable' } as const

/** The person's answer to what the wait asks them. */
const told = (note: string): Step => ({
  call: 'AnswerStuck',
  with: { attentionId: '$shown.attention.0.id', answer: { kind: 'tell', note } },
  during: true,
})

/** Waits until its thread says so. */
const says = (words: string): Step => ({ call: 'GetThread', with: { threadId: '$task.threadId' }, until: words, during: true })

/** What it was told, read in a turn, up to where it says so: the clock moves no further before that, as its turn begins in its own time. */
const reads = (words: string): ReadonlyArray<Step> => [...goesOn(1), says(words)]

/**
 * Its wait looked at for the first time, a second after its turn, which goes by on the computer's own clock (`SHORT_SLEEP`): the
 * clock here is moved on no further before that, or how far it had come by then would be a matter of how fast the harness is.
 */
const begins: ReadonlyArray<Step> = [says('Waiting: '), ...goesOn(1), says('"lastCheck":"2026')]

/** All but the feed: which step hears that first look is a matter of time too. */
const APART = ['answers ›', 'database ›', 'disk ›']

/** What came of words said while it waits: which the log hears first, their turn or the card they moved, goes by the computer too. */
const TOLD = [
  'answers ›',
  'disk ›',
  ...['runs', 'node_attempts', 'user_inputs', 'turn_deliveries', 'thread_items', 'provider_sessions'].map(
    (table) => `database › ${table} ›`,
  ),
]

/** A lead that waits on something outside with its step open: what it may wait on, and what ends the wait. */
export const outside: ReadonlyArray<Scenario> = [
  {
    name: 'a lead that waits for a time, told why where it can’t, and goes on once it comes',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      lead: [
        [
          refused(' \n', [time('09:02:00')]),
          refused('x'.repeat(241), [time('09:02:00')]),
          refused('Nothing', []),
          refused('Never', [{ kind: 'weather' }]),
          refused('The release', [time('09:02:00')], { timeout_seconds: 0 }),
          refused('The release', [time('09:02:00')], { timeout_seconds: 604_801 }),
          refused('The release', [time('09:02:00')], { timeout_seconds: 60 }),
          refused('The release', [time('27:02:00')]),
          refused('The release', [checks(' ', 'checks_passed')]),
          refused('The release', [pull(0, 'merged')]),
          refused('The release', [pull(1, 'merged')]),
          waits(' The  release\n goes out ', [time('09:02:00'), time('09:20:00')]),
          waits('Something else', [time('09:03:00')]),
          { call: 'finish_step', input: { summary: 'Done.' }, refused: true },
          stillSays('I wait for it.'),
        ],
        ends,
      ],
    },
    steps: [...under(['ledger']), ...begins, ...goesOn(11), ...looked, ...goesOn(16), ...looked],
  },
  {
    name: 'a lead that waits for a time and is told something first: its wait is over, and the time starts nothing',
    seed: 'opened',
    compared: TOLD,
    folders: MADE,
    turns: {
      lead: [
        [waits('The release', [time('09:03:00')]), stillSays('I wait.')],
        [{ say: 'I look at the tax first.' }, { steered: 'takes' }],
      ],
    },
    leftAtWork: true,
    steps: [
      ...under(['ledger']),
      ...begins,
      ...goesOn(5),
      tells('Look at the tax first.'),
      ...reads('I look at the tax first.'),
      ...goesOn(3),
      ...looked,
      ...goesOn(30),
      ...looked,
    ],
  },
  {
    name: 'a lead that waits for a time and is told something by a client of the API: it reads that, and waits on for its time',
    seed: 'opened',
    compared: TOLD,
    folders: MADE,
    turns: {
      lead: [[waits('The release', [time('09:01:00')]), stillSays('I wait.')], [{ say: 'Noted.' }], ends],
    },
    steps: [
      ...under(['ledger']),
      ...begins,
      ...goesOn(1),
      { ...tells('The build is green.'), as: 'actor' } as Step,
      ...reads('Noted.'),
      ...goesOn(1),
      ...looked,
      ...goesOn(12),
      ...looked,
    ],
  },
  {
    name: 'a lead whose wait ran out while nothing looked, what it waits for come by then: it goes on, and nobody is asked',
    seed: 'fresh',
    compared: APART,
    folders: hosted,
    turns: {
      lead: [[waits('The fix is merged', [pull(1, 'merged')], { timeout_seconds: 60 }), stillSays('I wait for it.')], ends],
    },
    steps: [
      ...onHost(true).slice(0, -1),
      { host: [opens('Retry checkout')] },
      ...onHost(true).slice(-1),
      ...begins,
      { host: [{ act: 'merge', number: 1 }] },
      // As a computer that slept has it.
      { do: 'advance', ms: 120_000, during: true },
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a lead whose wait ran out while the computer slept, its host out of reach as it woke: it goes on once that can be read',
    seed: 'fresh',
    compared: APART,
    folders: hosted,
    turns: {
      lead: [[waits('The fix is merged', [pull(1, 'merged')], { timeout_seconds: 60 }), stillSays('I wait for it.')], ends],
    },
    steps: [
      ...onHost(true).slice(0, -1),
      { host: [opens('Retry checkout')] },
      ...onHost(true).slice(-1),
      ...begins,
      { host: [{ act: 'merge', number: 1 }, away] },
      { do: 'advance', ms: 3 * 3_600_000, during: true },
      ...looked,
      // Asleep again through its next look, and again with no network: the hour it has to be read in starts over.
      { host: [away] },
      { do: 'advance', ms: 3 * 3_600_000, during: true },
      ...looked,
      { do: 'advance', ms: 900_000, during: true },
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a lead whose wait ran out on a host that can’t be read for an hour, which the person is asked about',
    seed: 'fresh',
    compared: APART,
    folders: hosted,
    turns: {
      lead: [[waits('The fix is merged', [pull(1, 'merged')], { timeout_seconds: 60 }), stillSays('I wait for it.')]],
    },
    steps: [
      ...onHost(true).slice(0, -1),
      { host: [opens('Retry checkout')] },
      ...onHost(true).slice(-1),
      ...begins,
      // Awake all the while, so each look comes as it is due, and none of them reads it.
      ...Array.from({ length: 16 }).flatMap((): Array<Step> => [{ host: [away] }, { do: 'advance', ms: 300_000, during: true }]),
      says('couldn’t read whether it was met'),
      ...looked,
    ],
  },
  {
    name: 'a lead whose wait runs out, which the person is asked about, and their answer starts it again',
    seed: 'fresh',
    compared: APART,
    folders: hosted,
    turns: {
      lead: [
        [
          refused('The fix', [{ ...pull(1, 'merged'), repository: 'ledger' }]),
          waits('The fix is merged', [pull(1, 'merged')], { timeout_seconds: 60 }),
          stillSays('I wait for it.'),
        ],
        ends,
      ],
    },
    steps: [
      ...onHost(true).slice(0, -1),
      { host: [opens('Retry checkout')] },
      ...onHost(true).slice(-1),
      ...begins,
      ...goesOn(5),
      ...looked,
      ...goesOn(14),
      ...looked,
      told('It is merged by hand.'),
      ...reads('Done.'),
      ...goesOn(3),
      ...looked,
    ],
  },
  {
    name: 'a lead that waits for a pull request to change, another’s checks and a branch’s, all of them, and goes on with the last',
    seed: 'fresh',
    compared: APART,
    folders: hosted,
    turns: {
      lead: [
        [
          waits('Both are through', [pull(1, 'changed'), pull(2, 'checks_complete'), checks('main', 'checks_passed'), time('09:01:00')], {
            mode: 'all',
          }),
          stillSays('I wait for them.'),
        ],
        ends,
      ],
    },
    steps: [
      ...onHost(true).slice(0, -1),
      { host: [opens('Retry checkout'), opens('Send receipts'), stands(1, 'running'), stands(2, 'running')] },
      ...onHost(true).slice(-1),
      ...begins,
      ...goesOn(7),
      ...looked,
      { host: [stands(1, 'passed'), { act: 'comment', number: 1, author: 'sam', body: 'Looks fine.' }] },
      ...goesOn(8),
      ...looked,
      { host: [stands(2, 'failed')] },
      ...goesOn(8),
      ...looked,
      { host: [{ act: 'checksAt', sha: 'main', state: 'passed' }] },
      ...goesOn(12),
      ...looked,
    ],
  },
  {
    name: 'a lead that waits for a pull request someone closes, which the person is asked about, and one it can’t read',
    seed: 'fresh',
    compared: APART,
    folders: hosted,
    turns: {
      lead: [
        [waits('The fix is merged', [pull(1, 'merged')]), stillSays('I wait for it.')],
        [refused('Another', [pull(9, 'changed')]), waits('Another', [pull(9, 'merged')]), stillSays('I wait for another.')],
      ],
    },
    steps: [
      ...onHost(true).slice(0, -1),
      { host: [opens('Retry checkout')] },
      ...onHost(true).slice(-1),
      ...begins,
      ...goesOn(7),
      { host: [{ act: 'close', number: 1 }] },
      ...goesOn(8),
      ...looked,
      told('Wait for the other one.'),
      ...reads('I wait for another.'),
      ...goesOn(1),
      says('cannot read its target'),
      ...goesOn(6),
      ...looked,
    ],
  },
  {
    name: 'a lead whose wait can’t be read for a while: it looks again when its host allows, and later each time',
    seed: 'fresh',
    compared: APART,
    folders: hosted,
    turns: {
      lead: [[waits('The fix is merged', [pull(1, 'merged')]), stillSays('I wait for it.')], ends],
    },
    steps: [
      ...onHost(true).slice(0, -1),
      { host: [opens('Retry checkout')] },
      ...onHost(true).slice(-1),
      ...begins,
      ...goesOn(3),
      { host: [{ act: 'fail', method: 'change', reason: 'rate_limited', message: 'Slow down.', retryAt: '2026-12-01T09:02:00.000Z' }] },
      ...goesOn(8),
      ...looked,
      { host: [{ act: 'merge', number: 1 }] },
      ...goesOn(22),
      ...looked,
    ],
  },
]
