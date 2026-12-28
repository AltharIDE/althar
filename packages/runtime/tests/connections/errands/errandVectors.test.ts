import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, expect, it } from '@effect/vitest'
import { Effect } from 'effect'

import * as notes from '../../../src/connections/errands/errandNotes'
import { stepReceipt } from '../../../src/connections/errands/errandReceipts'
import { errandLines } from '../../../src/connections/errands/errands'
import { errandRows } from '../../support/sessionSeeds'
import { at, idOf, overStore, PROJECT, row, TASK } from '../../support/storeVectors'

/*
 * What an errand says in its thread and in a brief, for the Rust that says it to say the same
 * (apps/runtime/crates/place/src/errands).
 */

const FILE = new URL('../../../../../apps/runtime/crates/place/tests/vectors/errands.json', import.meta.url)
const { kept, vector } = vectors(FILE)
afterAll(kept)

type Step = notes.SaidStep

const PULL = 'https://github.com/acme/app/pull/957'
const NEXT = 'https://github.com/acme/app/pull/958'
const LONG = 'and then once more, with every check there is, on each computer the team has '

const step = (tool: string, target: string, more: Partial<Step> = {}): Step => ({ tool, target, waits: [], ...more })

const MERGE = step('merge_pull_request', PULL, { waits: [{ kind: 'checks_passed' }] })
const TAG = step('push_tag', 'acme/app v0.9.0')
const RELEASE = step('publish_release', 'https://github.com/acme/app/releases/tag/v0.9.0')
const LONGEST = step('push_tag', 'acme/app v0.9.0', { says: `Tag the release ${LONG.repeat(5)}` })

const STEPS: Readonly<Record<string, ReadonlyArray<Step>>> = {
  none: [],
  one: [MERGE],
  two: [TAG, MERGE],
  three: [MERGE, TAG, RELEASE],
  four: [MERGE, TAG, RELEASE, step('merge_pull_request', NEXT)],
  five: [TAG, MERGE, RELEASE, step('merge_pull_request', NEXT), TAG],
  long: [LONGEST, MERGE],
}

const WAITS = [
  'task_pull_request',
  'review_settled',
  'lead_done',
  'post_merge',
  'run',
  'draft',
  'Checks Passed',
  'review',
  'approved-by',
  'merge_queue',
  'merge_train',
  'merge_line',
  'merge_in_flight',
  'pr_merged',
  'opened',
  'release',
  'published',
  'some_thing',
  '_',
].map((kind) => ({ kind }))

const REASONS = [
  null,
  '',
  'You said to wait.',
  'The person said to wait. Read it with read_errands. Ask again.',
  'A new objection needs the person’s word again. The person’s own reason: not on a Friday!',
  'It waits for the person’s fresh message.',
  'GitHub is down. Version 1.2.3 is out',
  '... What is this?? Nobody knows',
  'PR is closed.',
  `It is long ${LONG.repeat(5)}`,
]

const PLAIN = { why: 'Althar can’t tell when it’s merged', can: 'Ask for it again.' }

const HAPPENED: readonly [notes.Happened, notes.Happened, notes.Happened] = [
  { said: 'v0.9.0 is tagged already', links: [{ label: 'v0.9.0', url: 'https://github.com/acme/app/releases/tag/v0.9.0' }] },
  { said: '#957 is merged', links: [{ label: '#957', url: PULL }] },
  { said: 'its run failed', links: [{ label: 'nowhere', url: PULL }] },
]
const [TAGGED, MERGED, FAILED] = HAPPENED

const TARGETS = [
  PULL,
  `${PULL} thread PRRT_1`,
  `${PULL} comment 12`,
  'https://github.com/acme/app/issues/4?x=1',
  'https://bitbucket.org/acme/app/pull-requests/3',
  'https://gitlab.com/acme/app/-/merge_requests/12',
  'https://github.com/acme/app/releases/tag/v1%2F0',
  'https://linear.app/acme/issue/DEV-145/the-total',
  'https://acme.atlassian.net/browse/OPS-7',
  'https://www.example.com/a/b',
  `https://www.example.com/${'a-long-part/'.repeat(6)}`,
  'task:fix-the-total',
  'acme/app main',
]

const PROSE = [
  `Opened PR #957 (${PULL}).`,
  `Opened a pull request (${PULL}), and more`,
  `See ${PULL}, ${NEXT}; and ${PULL}.`,
  `See (${PULL} there) and https://example.com/`,
  `Its page: https://example.com/${'a-very-long-name-'.repeat(4)}?x=1#y (https://example.com/some/file%20name.txt)`,
  `At (https://example.com/one/two), then https://example.com/three/?four`,
  'Nothing here',
]

const TOOLS: ReadonlyArray<readonly [tool: string, request: Readonly<Record<string, unknown>>]> = [
  ['request_pull_request_reviewers', {}],
  ['request_pull_request_reviewers', { reviewers: ['one', 2] }],
  ['request_pull_request_reviewers', { reviewers: ['one', 'two'], teams: ['three'] }],
  ['request_pull_request_reviewers', { reviewers: ['one', 'two'], teams: ['three', 'four'] }],
  ['resolve_review_thread', { resolved: false }],
  ['resolve_review_thread', { resolved: true }],
  ['mark_pull_request_draft', {}],
  ['merge_pull_request', {}],
  ['post_review', { verdict: 'APPROVE' }],
  ['post_review', { verdict: 'request_changes' }],
  ['post_review', { verdict: 4 }],
  ['change_issue_relation', {}],
  ['upload_issue_attachment', {}],
  ['edit_issue_comment', {}],
  ['reply_to_issue_comment', {}],
  ['push_some_tag', {}],
]

const ANSWERS = [
  '',
  '  Merged it.\n It is on main.  ',
  `Merged it (${PULL}).`,
  `Merged ${LONG.repeat(5)}`,
  `Merged ${PULL} ${LONG.repeat(5)}`,
  `Merged${'x'.repeat(300)}`,
  '"words"',
  '12',
  'null',
  '[1]',
  '{}',
  '{"status":200,"body":{"id":1,"message":"Kept"}}',
  '{"status":404,"body":{"message":"Not Found"}}',
  '{"status":422,"body":{"message":4,"errors":["It is not mergeable"]}}',
  '{"status":422,"body":{"error":"Refused","errors":[]}}',
  '{"status":422,"body":{"errors":[{"message":"It is not mergeable"}]}}',
  '{"status":422,"body":{"errors":[{"code":"x"}]}}',
  '{"status":422,"body":{"errors":[null]}}',
  '{"status":500,"body":"gone"}',
  '{"status":"500","body":null}',
  JSON.stringify({ status: 200, body: { text: LONG.repeat(80) } }),
]

const FAILURES = ['', 'Refused.', `It is not mergeable: see ${PULL}`, 'Read it with read_errands.', `No: ${LONG.repeat(5)}`]

describe('what an errand says', () => {
  it('names a target and links a sentence’s addresses', () => {
    for (const target of TARGETS) vector(`label of ${target}`, { does: 'label', target }, notes.labelOf(target))
    for (const prose of PROSE) vector(`prose of ${prose}`, { does: 'prose', prose }, notes.linkProse(prose))
    expect(notes.labelOf('nothing')).toBeNull()
  })

  it('says a step and what it waits for', () => {
    const steps: ReadonlyArray<Step> = [
      ...['', ' merge the 0.9.0 one. ', null].map((says) => step('merge_pull_request', 'task:fix-the-total', { says })),
      ...['merge_pull_request', 'push_tag', 'publish_release', 'approve_release_run', 'mcp__althar__close_issue', '_'].flatMap((tool) => [
        step(tool, PULL),
        step(tool, 'acme/app 1.2.3-rc.1'),
        step(tool, 'acme/app main', { request: { tag: ' v2.0 ' } }),
        step(tool, 'acme/app main', { request: { tag: 2 } }),
      ]),
      ...WAITS.map((wait) => step('push_tag', 'v1', { waits: [wait] })),
      step('push_tag', 'v1', { waits: WAITS }),
      step('push_tag', 'v1', { waits: WAITS.slice(0, 2) }),
      step('push_tag', 'v1', { waits: WAITS.slice(0, 3) }),
      ...['Once it’s green.', 'When GitHub is up', 'PR is in', ' '].map((says) =>
        step('push_tag', 'v1', { waits: [{ kind: 'odd', says }] }),
      ),
    ]
    for (const [n, one] of steps.entries())
      vector(`step ${n}`, { does: 'step', step: one }, [notes.stepWords(one), notes.waitsWords(one), one.waits.map(notes.knownWait)])
    for (const [name, watched] of [
      ['all', WAITS.map((wait) => wait.kind)],
      ['some', ['run', 'draft']],
      ['none', []],
    ] as const)
      vector(
        `watched: ${name}`,
        { does: 'unwatched', steps: [step('a', 'b', { waits: WAITS })], watched },
        notes.unwatched([step('a', 'b', { waits: WAITS })], watched) ?? null,
      )
    const odd = [step('a', 'b', { waits: [{ kind: 'some_thing' }] })]
    vector('watched: nothing known', { does: 'unwatched', steps: odd, watched: [] }, notes.unwatched(odd, []) ?? null)
    for (const reason of REASONS) vector(`reason ${reason}`, { does: 'reason', reason }, notes.plainReason(reason))
  })

  it('says what a step’s tool answered, or that it failed', () => {
    for (const [n, [tool, request]] of TOOLS.entries()) {
      vector(`tool ${n}`, { does: 'answer', tool, target: PULL, request, answer: '{}' }, notes.stepNote(tool, PULL, request, '{}'))
      const failed = '{"status":404,"body":{"message":"Not Found"}}'
      vector(
        `tool ${n}, refused`,
        { does: 'answer', tool, target: 'acme/app main', request, answer: failed },
        notes.stepNote(tool, 'acme/app main', request, failed),
      )
      vector(
        `tool ${n}, failed`,
        { does: 'failed', tool, target: PULL, request, message: 'No.', uncertain: false },
        notes.failedNote(tool, PULL, request, 'No.', false),
      )
    }
    for (const [n, answer] of ANSWERS.entries())
      for (const target of [PULL, `task:${'fix-the-total-'.repeat(5)}`])
        vector(
          `answer ${n} for ${target.slice(0, 5)}`,
          { does: 'answer', tool: 'push_some_tag', target, request: {}, answer },
          notes.stepNote('push_some_tag', target, {}, answer),
        )
    for (const target of TARGETS) {
      const asked = { tool: 'push_some_tag', target, request: {} }
      vector(`answer on ${target}`, { does: 'answer', ...asked, answer: 'null' }, notes.stepNote('push_some_tag', target, {}, 'null'))
      vector(
        `failure on ${target}`,
        { does: 'failed', ...asked, message: 'No.', uncertain: false },
        notes.failedNote('push_some_tag', target, {}, 'No.', false),
      )
    }
    for (const [n, message] of FAILURES.entries())
      for (const uncertain of [true, false])
        for (const [name, of] of [
          ['none', undefined],
          ['its own', LONGEST],
          ['another', RELEASE],
        ] as const)
          vector(
            `failure ${n}, ${uncertain ? 'uncertain' : 'certain'}, of ${name}`,
            {
              does: 'failed',
              tool: 'push_tag',
              target: `${NEXT} thread 1`,
              request: {},
              message,
              uncertain,
              ...(of === undefined ? {} : { step: of }),
            },
            notes.failedNote('push_tag', `${NEXT} thread 1`, {}, message, uncertain, of),
          )
  })

  it('says how an errand goes', () => {
    for (const [name, steps] of Object.entries(STEPS)) {
      vector(`kept ${name}`, { does: 'kept', words: ' Ship it ', steps }, notes.keptNote(' Ship it ', steps))
      vector(`resumed ${name}`, { does: 'resumed', steps }, notes.resumedNote(steps))
      for (const [n, reason] of REASONS.entries()) {
        vector(`held ${name} ${n}`, { does: 'held', steps, reason }, notes.heldNote(steps, reason))
        vector(`called off ${name} ${n}`, { does: 'called off', steps, reason, byPerson: false }, notes.calledOffNote(steps, reason, false))
      }
      vector(
        `called off ${name} by them`,
        { does: 'called off', steps, reason: 'No', byPerson: true },
        notes.calledOffNote(steps, 'No', true),
      )
      vector(`held ${name}, plainly`, { does: 'held', steps, reason: null, plain: PLAIN }, notes.heldNote(steps, null, PLAIN))
      vector(
        `held ${name}, with nothing to do`,
        { does: 'held', steps, reason: null, plain: { why: 'No' } },
        notes.heldNote(steps, null, { why: 'No' }),
      )
      vector(`still paused ${name}`, { does: 'still', paused: true, reason: 'Wait', steps }, notes.stillNote(true, 'Wait', steps))
      vector(`still ${name}`, { does: 'still', paused: false, reason: null, steps }, notes.stillNote(false, null, steps))
      vector(
        `still ${name}, quiet`,
        { does: 'still', paused: false, reason: null, steps, quiet: 'three days' },
        notes.stillNote(false, null, steps, undefined, 'three days'),
      )
      for (const [n, done] of [[], [TAGGED], HAPPENED].entries()) {
        vector(
          `settled ${name} after ${n}`,
          { does: 'settled', done, left: steps, happened: MERGED },
          notes.settledNote(done, { steps, happened: MERGED }),
        )
        vector(
          `ended ${name} after ${n}`,
          { does: 'ended', done, steps, happened: FAILED, can: 'Ask again.' },
          notes.endedNote(done, steps, FAILED, 'Ask again.'),
        )
      }
      vector(
        `theirs ${name}`,
        { does: 'yours', steps, happened: MERGED, can: 'Approve it there.' },
        notes.yoursNote(steps, MERGED, 'Approve it there.'),
      )
      vector(`theirs ${name}, with nothing to do`, { does: 'yours', steps, happened: TAGGED, can: '' }, notes.yoursNote(steps, TAGGED, ''))
      const [next] = steps
      const note = { title: 'Merged #957.', links: [{ label: '#957', url: PULL }], details: 'All of it' }
      vector(`after ${name}`, { does: 'after', note, ...(next === undefined ? {} : { next }) }, notes.afterStep(note, next))
      if (next !== undefined)
        for (const [n, done] of [[TAGGED], [FAILED, MERGED]].entries())
          vector(`on from ${n} to ${name}`, { does: 'progress', done, next }, notes.progressNote(done, next))
      const standing = steps.map((one, index) => ({
        step: one,
        done: index % 2 === 1,
        task: index === 0 ? { id: TASK, title: 'Fix the total' } : null,
      }))
      vector(`left of ${name}`, { does: 'left', steps: standing }, notes.mergesLeft(standing))
    }
    vector('settled', { does: 'settled', done: HAPPENED }, notes.settledNote(HAPPENED))
    const unnamed = [
      { step: step('merge_pull_request', 'task:one'), done: false, task: null },
      { step: step('merge_pull_request', 'task:two'), done: false, task: { id: TASK, title: null } },
      { step: step('merge_pull_request', 'task:three'), done: false, task: { id: TASK, title: 'Fix the total' } },
    ]
    vector('left with no pull request', { does: 'left', steps: unnamed }, notes.mergesLeft(unnamed))
  })
})

/** A step's own action, as its receipt keeps it. */
const receipt = (n: number, state: string, target: string, said: string | null = null) =>
  row('mutation_receipts', {
    id: idOf('mut', n),
    project_id: PROJECT,
    work_item_id: idOf('work', 1),
    operation: 'push_tag',
    target,
    state,
    created_at: at(-20),
    said_at: said,
  })

const RECEIPTS = [
  receipt(1, 'intended', 'v1'),
  receipt(2, 'uncertain', 'v2'),
  receipt(3, 'confirmed', 'v3'),
  receipt(4, 'confirmed', 'v4', at()),
  receipt(5, 'failed', 'v5'),
  // The last made of two counts.
  receipt(6, 'intended', 'v6'),
  receipt(7, 'confirmed', 'v6'),
]

const ERRANDS = [
  ...errandRows(1, { words: 'Ship “it”\nnow' }, [
    { target: PULL, tool: 'merge_pull_request', task_id: TASK, head: 'a1b2c3', state: 'done' },
    {
      waits: JSON.stringify([
        { kind: 'pr_merged', target: PULL },
        { kind: 'run', target: 'v1' },
      ]),
    },
    { task_id: TASK },
  ]),
  ...errandRows(2, { state: 'paused', reason: 'You said to wait' }, [{ task_id: TASK, head: 'a1b2c3' }]),
  ...errandRows(3, { state: 'done' }, [{ task_id: TASK }]),
]

describe('what is read of an errand', () => {
  it.effect('its steps, and what became of one’s own action', () =>
    Effect.gen(function* () {
      const read = yield* overStore({ seed: [...RECEIPTS, ...ERRANDS] }, () =>
        Effect.gen(function* () {
          return {
            ofProject: yield* errandLines(PROJECT),
            ofTask: yield* errandLines(PROJECT, TASK),
            receipts: yield* Effect.forEach(['v1', 'v2', 'v3', 'v4', 'v5', 'v6', 'v7'], (target) =>
              Effect.map(stepReceipt(PROJECT, { tool: 'push_tag', target }), (found) => found ?? null),
            ),
          }
        }),
      )
      vector('read', { does: 'read', seed: [...RECEIPTS, ...ERRANDS] }, read)
    }),
  )
})
