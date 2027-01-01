import type { Scenario } from '../src/index'
import { goesBy, type Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

const MADE = { books: {}, 'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n' } } } as const

/** A project of the scenario's own, and in it a task whose lead starts on it. */
const under: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
  {
    call: 'StartTask',
    with: { projectId: '$books.id', title: 'Round the amounts', steps: [lead], repositories: ['ledger'] },
    keep: 'task',
    during: true,
  },
]

const during = (step: Step): Step => ({ ...step, during: true }) as Step

/** What its thread says, waited for: what its agents do goes on in its own time. */
const said = (words: string): Step => ({ call: 'GetThread', with: { threadId: '$task.threadId' }, until: words, during: true })

const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown', during: true },
  { call: 'GetBoard', with: { projectId: '$books.id' }, during: true },
]

const starts = (name: string, more: Readonly<Record<string, string | boolean>> = {}) =>
  ({ call: 'start_helper', input: { name, brief: 'Say how the amounts are rounded, and write it down.', ...more } }) as const
const asks = (helper: string, message: string) => ({ call: 'ask_helper', input: { helper, message } }) as const
const stops = (helper: string) => ({ call: 'stop_helper', input: { helper } }) as const
const waits = [{ steered: 'takes' }] as const

/** What a lead hands to helpers, what comes back of them, and what ends them. */
export const helpers: ReadonlyArray<Scenario> = [
  {
    name: 'a lead hands its change to a helper, hears its result as a new turn, asks it more and lets it go',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [
          starts('No brief', { brief: ' \n ' }),
          starts('Elsewhere', { change: 'none' }),
          { ...starts('On no model', { model: 'No Such Model' }), refused: true },
          stops('Rounding'),
          asks('Rounding', 'Why?'),
          starts('Rounding'),
          starts('Beside it'),
          asks('Rounding', 'Why?'),
          { call: 'finish_step', input: { summary: 'Rounded.' }, refused: true },
          { say: 'A helper is on it.' },
        ],
        [asks('Rounding', '  '), asks(' rounding ', 'Why cents?\nAnd since when?'), { say: 'I asked it more.' }],
        [stops('Rounding'), asks('Rounding', 'And now?'), stops('Rounding'), ...waits],
      ],
      helper: [
        [
          { commit: 'rounding.md' },
          { call: 'start_helper', input: { name: 'Again', brief: 'More.' }, refused: true },
          { say: 'They are rounded to the cent.' },
        ],
        [{ say: 'Cents are what the bank takes.' }],
      ],
    },
    leftAtWork: true,
    recordInAnyOrder: true,
    steps: [...under, during(goesBy), during(goesBy), during(goesBy), ...looked],
  },
  {
    name: 'a helper that writes in a copy of its own, each time only what is new kept as a commit for its lead',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [[starts('Writes', { writes: true }), { say: 'It is on it.' }], [asks('Writes', 'Now the tenths.'), { say: 'Asked.' }], waits],
      helper: [
        [{ leaves: 'cents.md' }, { say: 'Written.' }],
        [{ leaves: 'tenths.md' }, { say: 'Those too.' }],
      ],
    },
    leftAtWork: true,
    recordInAnyOrder: true,
    steps: [...under, during(goesBy), during(goesBy), during(goesBy), during(goesBy), ...looked],
  },
  {
    name: 'a helper that only looks, in a copy of its own whose changes go with it',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [starts('Looks', { in_copy: true }), { say: 'It is on it.' }],
        [stops('Looks'), ...waits],
      ],
      helper: [[{ leaves: 'thrown.md' }]],
    },
    leftAtWork: true,
    recordInAnyOrder: true,
    steps: [...under, during(goesBy), during(goesBy), during(goesBy), ...looked],
  },
  {
    name: 'a helper the person stops as it works, said in its lead’s thread, and none by a name that isn’t there',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[starts('Rounding'), { say: 'A helper is on it.' }]], helper: [[{ say: 'Reading.' }, ...waits]] },
    recordInAnyOrder: true,
    steps: [
      ...under,
      during(goesBy),
      { call: 'GetBoard', with: { projectId: '$books.id' }, during: true },
      { call: 'StopHelper', with: { taskId: '$task.id', helper: 'None' }, during: true },
      { call: 'StopHelper', with: { taskId: '$task.id', helper: 'rounding' } },
      ...looked,
    ],
  },
  {
    name: 'a helper out of usage, its lead told at once with the models it may use',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [starts('Rounding'), { say: 'A helper is on it.' }],
        [asks('Rounding', 'Why?'), ...waits],
      ],
      helper: [[{ fail: 'usage-limit' }]],
    },
    leftAtWork: true,
    recordInAnyOrder: true,
    steps: [...under, during(goesBy), during(goesBy), during(goesBy), ...looked],
  },
  {
    name: 'a helper whose agent goes, asked again once it had answered, kept as it was',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [[starts('Rounding'), { say: 'A helper is on it.' }], [asks('Rounding', 'Why?'), { say: 'Asked.' }], waits],
      helper: [[{ say: 'To the cent.' }], [{ fail: 'gone' }]],
    },
    leftAtWork: true,
    recordInAnyOrder: true,
    steps: [...under, during(goesBy), during(goesBy), during(goesBy), during(goesBy), ...looked],
  },
  {
    name: 'a helper past its hour, stopped, its lead told',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [[starts('Rounding'), { say: 'A helper is on it.' }], [...waits]],
      helper: [[{ say: 'Reading.' }, ...waits]],
    },
    leftAtWork: true,
    recordInAnyOrder: true,
    steps: [...under, during(goesBy), during({ do: 'advance', ms: 61 * 60_000 }), during(goesBy), ...looked],
  },
  {
    name: 'a helper at work as Althar quits, carried on by the next launch',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [[starts('Rounding'), { say: 'A helper is on it.' }], [...waits]],
      helper: [[{ say: 'Reading.' }, ...waits], [{ say: 'They are rounded to the cent.' }]],
    },
    leftAtWork: true,
    recordInAnyOrder: true,
    // Its lead and its helper are both carried on as it starts, and the feed says whichever comes first.
    compared: ['answers', 'record', ...['helpers', 'thread_items', 'turns', 'provider_sessions'].map((table) => `database › ${table} `)],
    steps: [
      ...under,
      said('A helper is on it.'),
      during(goesBy),
      { relaunch: 'quit' },
      said('Carried on after Althar restarted.'),
      during(goesBy),
      during(goesBy),
      ...looked,
    ],
  },
  {
    name: 'a helper’s result its lead couldn’t be told of: it is told once it can be, and only once',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [[starts('Rounding'), { say: 'A helper is on it.' }], [{ say: 'To the cent, then.' }]],
      helper: [[{ say: 'They are rounded to the cent.' }]],
    },
    leftAtWork: true,
    recordInAnyOrder: true,
    steps: [
      { beside: [{ refuses: 'INSERT', of: 'user_inputs', when: "NEW.body LIKE '%What it said%'" }] },
      ...under,
      during(goesBy),
      during(goesBy),
      ...looked,
      { beside: [{ takes: 'user_inputs' }], during: true },
      during(goesBy),
      during(goesBy),
      { call: 'GetThread', with: { threadId: '$task.threadId' }, until: 'To the cent, then.', during: true },
    ],
  },
]
