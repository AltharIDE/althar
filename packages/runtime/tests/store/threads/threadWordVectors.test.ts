import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, expect, it } from 'vitest'

import type { LeftOut } from '../../../src/agents/tools/workerMcp'

import {
  callBegan,
  callEnded,
  discardedDrafts,
  drafted,
  type Drafts,
  heldDraft,
  inputWritten,
  noDrafts,
  plannedAnyway,
  resolved,
  writtenPick,
} from '../../../src/store/threads/drafts'
import { changeLinesWords, changeWords, linesOf, type Said } from '../../../src/store/threads/issueChangeWords'
import { clipped } from '../../../src/store/threads/lastDone'
import {
  LAST_MESSAGE_COORDINATOR,
  LAST_MESSAGE_LEAD,
  LAST_MESSAGE_REVIEWER,
  LAST_MESSAGE_REVIEWING,
  pointsBack,
  restateWords,
  RESTATE_START,
  type RoundItem,
  toRestate,
} from '../../../src/store/threads/lastMessage'
import { piecesOf } from '../../../src/store/threads/threads'
import { missingMcpKey, missingMcpWords } from '../../../src/store/words/words'

/*
 * What a thread's words and a coordinator's drafts are, for the Rust that says and follows them to do the same
 * (apps/runtime/crates/store/src: last_message, drafts, items/change_words, items/last_done, items/transcript, missing_mcp).
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/store/tests/vectors/threadWords.json', import.meta.url))
afterAll(kept)

const MESSAGES: ReadonlyArray<string> = [
  '',
  'All done.',
  'See above.',
  'As I just posted right above, it works.',
  'I summarized above; I summarised above.',
  'The proposal above stands.',
  "My full and final written-up plan's points above hold.",
  'The one two three four five above is too far.',
  'The button above the composer moved.',
  'The button above, the composer.',
  'These above 3 lines',
  'the above',
  'the the the the the the above',
  'this above that the plan above',
  'It is\nabove',
  'Everything is above',
  'It stands above\nand more',
  'It sits right above !',
  'Everything is up above the fold',
  'Earlier in this thread I said it.',
  'before in the chat',
  'I left it in the thread.',
  'It was said on the trail',
  'As sent earlier',
  'laid out earlier',
  'See my previous message',
  'the prior comment',
  'Please scroll back up',
  'scroll up',
  'as we proposed before',
  'I noted above',
  'It prints `see above` and "see above" and “the plan above”.',
  '```\nsee above\n```\nDone',
  '```\nsee above',
  '~~~\nsee above\n~~~ see above',
  '> see above\n  > the plan above\nDone',
  'x > see above',
  'SEE   ABOVE',
  'seen above-board',
  'the café above',
  'the a‑b above',
  'See\u00a0above',
  'unseen above',
]

const round = (...items: ReadonlyArray<readonly [kind: 'message' | 'report', text: string, thisTurn?: boolean]>) =>
  items.map(([kind, text, thisTurn = true]): RoundItem => ({ kind, text, thisTurn }))

const change = (key: string, more: object, rest: Partial<Said> = {}) => ({ key, change: more, ...rest }) as unknown as Said

const CHANGES: Readonly<Record<string, ReadonlyArray<Said>>> = {
  nothing: [change('A-1', {})],
  'every field': [
    change(
      'A-1',
      {
        status: { id: 's', name: 'Done' },
        close: true,
        priority: 'none',
        assignee: { add: [{ id: '1', name: 'Ada' }], remove: [{ id: '2', name: 'Bo' }] },
        labels: { add: [{ name: 'bug' }, { name: 'ui' }], remove: [{ name: 'docs' }] },
        project: { id: 'p', name: 'Checkout' },
        milestone: { id: 'm', name: 'One' },
        cycle: { id: 'c', name: 'Two' },
        parent: { ref: 'r', key: 'A-2' },
        estimate: 2.5,
        type: { id: 't', name: 'Bug' },
        components: [{ name: 'api' }, { name: 'web' }],
        due: '2026-11-05',
        title: 'New',
        description: 'Words',
      },
      { comment: 'Hello', link: { url: 'https://a.test', title: 'A' } },
    ),
  ],
  'every field cleared': [
    change('A-1', {
      assignee: null,
      project: null,
      milestone: null,
      cycle: null,
      parent: null,
      estimate: null,
      due: null,
      close: false,
      components: [],
    }),
    change('A-2', { priority: 'urgent', estimate: 3 }),
    change('A-3', { priority: 'high' }),
    change('A-4', { priority: 'medium' }),
    change('A-5', { priority: 'low' }),
  ],
  'one assignee': [
    change('A-1', { assignee: { add: [{ name: 'Ada' }, { name: 'Bo' }], remove: [] } }, { assignees: 'one' }),
    change('A-2', { assignee: { add: [], remove: [{ name: 'Bo' }] } }, { assignees: 'one' }),
    change('A-3', { assignee: { add: [], remove: [{ name: 'Bo' }] } }, { assignees: 'many' }),
    change('A-4', { labels: { add: [], remove: [] } }),
  ],
}

const LINES: ReadonlyArray<unknown> = [
  undefined,
  null,
  'lines',
  [],
  [
    { field: 'status', to: 'Done' },
    { field: 'labels', add: ['a'], remove: ['b', 'c'] },
  ],
  [{ field: 'assignees', add: [], remove: [], more: 1 }],
  [
    { field: 'link', to: null },
    { field: 'title', to: null },
  ],
  [{ field: 'nothing', to: 'x' }],
  [{ field: 'status' }],
  [{ field: 'status', to: 3 }],
  [{ field: 'status', add: ['a'], remove: [] }],
  [{ field: 'labels', to: 'x' }],
  [{ field: 'labels', add: ['a', 2], remove: [] }],
  [{ field: 'labels', add: ['a'] }],
  [{ field: 'labels', add: ['a'], remove: [], to: 'x' }],
  ...['close', 'assignee', 'project', 'milestone', 'cycle', 'parent', 'estimate', 'due', 'description', 'comment'].map((field) => [
    { field, to: null },
    { field, to: 'x' },
  ]),
]

/** A step in a turn of drafting: what `drafts.ts` is told, by its function's name. */
type Told = readonly [name: string, ...rest: ReadonlyArray<unknown>]
const who = { agentId: 'codex', model: null, effort: 'high' }

const TURNS: Readonly<Record<string, ReadonlyArray<Told>>> = {
  'a draft written field by field, then planned': [
    ['began', 'c1', 'draft_task', 'k1'],
    ['began', 'c1', 'draft_task', 'other'],
    ['written', 'c1', { title: '  ' }],
    ['written', 'c1', { title: ' Fix it ' }],
    ['written', 'c1', { title: 'Fix it', description: '' }],
    ['written', 'c1', [1]],
    ['drafted', { taskId: 't1', slug: 'fix-it', title: 'Fix it' }],
    ['drafted', { taskId: 't1', slug: 'again', title: 'Again' }],
    ['written', 'c1', { title: 'Too late' }],
    ['ended', 'c1', true],
    ['began', 'c2', 'propose_plan', 'k2'],
    ['written', 'c2', { task: 'fix-it', preset: 'small', lead: { model: 'm', effort: null }, review: { agent: 'codex' } }],
    ['resolved', 'c2', 'lead', who],
    ['resolved', 'c2', 'review', who],
    ['resolved', 'none', 'lead', who],
    ['written', 'c2', { review: null }],
    ['resolved', 'c2', 'review', who],
    ['held', 'k1'],
    ['held', 'k1'],
    ['held', 'nobody'],
    ['ended', 'c2', false],
    ['anyway', 't1'],
    ['anyway', 't1'],
    ['anyway', 'none'],
    ['discarded', ['t0', 't1']],
    ['discarded', ['t1']],
    ['ended', 'c2', true],
  ],
  'two drafts, and a plan taken for the wrong one': [
    ['began', 'c1', 'draft_task', 'k1'],
    ['began', 'c2', 'draft_task', 'k2'],
    ['began', 'p0', 'propose_plan', 'p0'],
    ['written', 'p0', { preset: 'x' }],
    ['written', 'c2', { title: 'Second' }],
    ['drafted', { taskId: 't2', slug: 'second', title: 'Second' }],
    ['drafted', { taskId: 't1', slug: 'first', title: 'First' }],
    ['drafted', { taskId: 't3', slug: 'third', title: 'Third' }],
    ['written', 'p0', { task: 'second', lead: 'someone' }],
    ['ended', 'p0', true],
    ['anyway', 't3'],
    ['began', 'p1', 'propose_plan', 'p1'],
    ['written', 'p1', { task: 'third' }],
    ['written', 'p1', { task: 'first', review: {} }],
    ['written', 'p1', { task: 'nobody' }],
    ['ended', 'p1', false],
    ['ended', 'c1', false],
    ['discarded', ['none']],
  ],
  'a draft that failed is none, and a plan with none waiting is nobody’s': [
    ['began', 'c1', 'draft_task', 'k1'],
    ['ended', 'c1', false],
    ['began', 'p1', 'propose_plan', 'p1'],
    ['resolved', 'p1', 'lead', who],
    ['ended', 'p1', false],
    ['began', 'c2', 'draft_task', 'k2'],
    ['drafted', { taskId: 't', slug: 's', title: 'T' }],
    ['ended', 'c2', false],
  ],
}

const told = (state: Drafts, [name, ...rest]: Told): { readonly state: Drafts; readonly said?: unknown } => {
  const [first, second, third] = rest as unknown as ReadonlyArray<never>
  switch (name) {
    case 'began':
      return { state: callBegan(state, first!, second!, third!) }
    case 'written': {
      const { state: next, ...picks } = inputWritten(state, first!, second!)
      return { state: next, said: picks }
    }
    case 'resolved':
      return { state: resolved(state, first!, second!, third!) }
    case 'ended':
      return { state: callEnded(state, first!, second!) }
    case 'drafted':
      return { state: drafted(state, first!) }
    default: {
      const next =
        name === 'held'
          ? heldDraft(state, first!)
          : name === 'anyway'
            ? plannedAnyway(state, first!)
            : discardedDrafts(state, new Set<string>(first! as ReadonlyArray<string>))
      return { state: next, said: next !== state }
    }
  }
}

const LEFT: Readonly<Record<string, ReadonlyArray<LeftOut>>> = {
  none: [],
  one: [{ name: 'linear', why: 'update' }],
  several: [
    { name: 'b', why: 'missing', program: '/usr/local/bin/uvx/' },
    { name: 'a', why: 'checking', program: 'npx' },
    { name: 'ä "q"', why: 'unreachable' },
    { name: 'c', why: 'missing', program: '/' },
    { name: 'd', why: 'missing', program: 'C:\\tools\\x.exe' },
  ],
}

describe('a thread’s words', () => {
  it('says what each role is told of its last message', () => {
    vector('last message: told', null, {
      lead: LAST_MESSAGE_LEAD,
      reviewing: LAST_MESSAGE_REVIEWING,
      reviewer: LAST_MESSAGE_REVIEWER,
      coordinator: LAST_MESSAGE_COORDINATOR,
      restate: restateWords('see above'),
      start: RESTATE_START,
    })
    expect(restateWords('x').startsWith(RESTATE_START)).toBe(true)
  })

  it('knows a message that points back', () => {
    vector(
      'last message: points back',
      MESSAGES,
      MESSAGES.map((text) => pointsBack(text) ?? null),
    )
    const rounds = [
      round(),
      round(['message', 'See above.']),
      round(['message', 'The whole proposal, said out.'], ['message', 'See above.'], ['report', '  ']),
      round(['message', 'The whole proposal, said out.'], ['message', 'See above.', false]),
      round(['report', 'A long report of all of it.'], ['message', 'See above.']),
      round(['message', 'Short.'], ['report', 'It is done, as noted above, all of it.']),
      round(['message', 'The whole proposal, said out.'], ['report', 'See above.']),
      round(['message', 'The whole proposal, said out.'], ['report', 'All of it.']),
      round(['message', '  See above  '], ['message', 'See above']),
    ]
    vector(
      'last message: to restate',
      rounds,
      rounds.map((one) => toRestate(one) ?? null),
    )
  })

  it('says changes to issues', () => {
    for (const [name, entries] of Object.entries(CHANGES))
      vector(`issue change: ${name}`, entries, { lines: entries.map((entry) => linesOf(entry)), words: changeWords(entries) })
    vector(
      'issue change: lines kept',
      LINES.map((lines) => [lines ?? null]),
      LINES.map(changeLinesWords),
    )
  })

  it('cuts a line to a length', () => {
    const lines: ReadonlyArray<readonly [string, number]> = [
      ['', 10],
      ['  a \n b\t c ', 10],
      ['exactly ten', 11],
      ['one two three four', 12],
      ['one, two;;; three', 12],
      ['averyveryverylongword then', 12],
      ['ab cdefghijklmnop', 6],
      ['abcd efghijklmnop', 6],
      ['............', 6],
      ['€€€€ €€€€ €€€€', 9],
    ]
    vector(
      'last done: clipped',
      lines,
      lines.map(([line, most]) => clipped(line, most)),
    )
    const long: ReadonlyArray<readonly [string, number]> = [
      ['short', 5],
      ['longer than that', 10],
      ['x'.repeat(41), 20],
      ['x'.repeat(24), 20],
      ['abcd', 3],
      ['ÄÖÜ äöü ß — “quoted” words', 12],
    ]
    vector(
      'transcript: pieces',
      long,
      long.map(([line, budget]) => piecesOf(line, budget)),
    )
  })

  it('follows a coordinator’s drafts', () => {
    for (const [name, steps] of Object.entries(TURNS)) {
      let state = noDrafts
      const after = steps.map((step) => {
        const { state: next, said } = told(state, step)
        state = next
        return { drafts: state.drafts, said: said ?? null }
      })
      vector(`drafts: ${name}`, steps, after)
    }
    const picks = [
      null,
      'x',
      {},
      { model: ' ' },
      { model: ' m ' },
      { agent: 'a', effort: 'high' },
      { agent: 'a', model: 'm', effort: null },
      { agent: 'a', effort: 3 },
    ]
    vector(
      'drafts: picks',
      picks,
      picks.map((pick) => writtenPick(pick) ?? null),
    )
  })

  it('says the MCP servers a worker lacks', () => {
    for (const [name, left] of Object.entries(LEFT))
      vector(`missing mcp: ${name}`, left, { words: missingMcpWords('The “big” one', left), key: missingMcpKey('worker', left) })
  })
})
