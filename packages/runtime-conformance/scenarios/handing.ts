import type { Scenario } from '../src/index'
import { goesBy, opened, said, type Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

/** One dot, as a GIF, whose every byte is a letter's. */
const DOT = 'GIF89a\x01\x00\x01\x00\x00\x00\x00;'

/** A project of the scenario's own, with a repository that has pictures in it. */
const MADE = {
  books: {},
  'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n', 'shots/ledger.gif': DOT, 'shots/words.png': 'words' } },
} as const

/** The project, and in it a task whose lead starts on it. */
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

const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown', during: true },
  { call: 'GetBoard', with: { projectId: '$books.id' }, during: true },
]

/** What a turn's lead is told of its goal names the turn it reports by. */
const reports = (status: string, detail: string) => (given: string) => ({
  status,
  detail,
  turn: /Use report_goal with turn (\S+)\./.exec(given)?.[1] ?? null,
})

/** What a lead shows, reports and hands of its work, each answer or refusal as its tools give it. */
export const handing: ReadonlyArray<Scenario> = [
  {
    name: 'a lead shows the person pictures in its thread, and is told why where one can’t be shown',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [
          { call: 'read_gallery' },
          { call: 'show_pictures', input: { pictures: [{ path: 'shots/ledger.gif', caption: ' The ledger ' }] } },
          {
            call: 'show_pictures',
            input: {
              pictures: [
                { path: 'shots/ledger.gif', caption: 'Before' },
                { path: './shots/ledger.gif', caption: 'After' },
              ],
            },
          },
          { call: 'show_pictures', input: { pictures: [] }, refused: true },
          { call: 'show_pictures', input: { pictures: [{ path: 'shots/gone.gif', caption: 'Gone' }] }, refused: true },
          { call: 'show_pictures', input: { pictures: [{ path: 'shots/words.png', caption: 'Words' }] }, refused: true },
          { call: 'show_pictures', input: { pictures: [{ path: 'one.ts', caption: 'Code' }] }, refused: true },
          { call: 'show_pictures', input: {}, refused: true },
          { steered: 'takes' },
        ],
      ],
    },
    leftAtWork: true,
    steps: [...under, during(goesBy), ...looked],
  },
  {
    name: 'a lead reports on the goal the person set: on its way, and then met',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [
          { call: 'report_goal', input: { status: 'progress', detail: 'Half of it.', turn: 'turn_none' }, refused: true },
          { call: 'report_goal', input: { status: 'progress', detail: 'Half of it.', turn: null }, refused: true },
          { call: 'report_goal', input: { status: 'done', detail: 'All of it.', turn: null }, refused: true },
          { call: 'report_goal', input: reports('progress', '  '), refused: true },
          { call: 'report_goal', input: reports('progress', ' Half of the amounts are in cents. ') },
          { call: 'report_goal', input: reports('complete', 'Every amount is in cents.') },
          { call: 'report_goal', input: reports('blocked', 'It is over.'), refused: true },
          { steered: 'takes' },
        ],
      ],
    },
    leftAtWork: true,
    steps: [
      { online: false },
      ...under,
      {
        call: 'SetThreadGoal',
        with: { threadId: '$task.threadId', control: { action: 'set', objective: 'Every amount in whole cents' } },
        during: true,
      },
      { online: true, during: true },
      during(goesBy),
      ...looked,
    ],
  },
  {
    name: 'a lead asks the person before it goes on, and their words start it again',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [
          { call: 'wait_for_person', input: { question: ' \n ' }, refused: true },
          { call: 'wait_for_person', input: { question: 'x', make_it_a_task: true } },
          { call: 'wait_for_person', input: { question: ' Whole cents,\n or  tenths? ' } },
          { call: 'wait_for_person', input: { question: 'And the old ones?' } },
          { say: 'I wait.' },
        ],
        [{ steered: 'takes' }],
      ],
    },
    leftAtWork: true,
    steps: [
      ...under,
      during(goesBy),
      ...looked,
      { call: 'GetHome', during: true },
      {
        call: 'AnswerStuck',
        with: { attentionId: '$shown.attention.0.id', answer: { kind: 'tell', note: 'Whole cents.' } },
        during: true,
      },
      during(goesBy),
      ...looked,
    ],
  },
  {
    name: 'a coordinator that asks as a lead does is told to ask in its thread',
    seed: 'opened',
    turns: { coordinator: [[{ call: 'wait_for_person', input: { question: 'Whole cents?' }, refused: true }]] },
    steps: [...opened, said('Round the amounts.'), goesBy],
  },
]
