import type { Scenario } from '../src/index'
import { works, type Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

/** A project of the scenario's own, with a repository, where a file may be in the way of its worktrees. */
const MADE = { books: {}, 'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n' } } } as const

const inBooks = (title: string, keep: string): Step => ({
  call: 'StartTask',
  with: { projectId: '$books.id', title, steps: [lead], repositories: ['ledger'] },
  keep,
})

/** The project, and in it a task that waits for the connection to start. */
const opened: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
]
const waiting: ReadonlyArray<Step> = [...opened, { online: false }, inBooks('Round the amounts', 'task')]

const minutes = (count: number): Step => ({ do: 'advance', ms: count * 60_000, during: true })

const turned = (agentId: 'claude-code' | 'codex', off: boolean): Step => ({ call: 'SetAgentOff', with: { agentId, off }, during: true })

/** A turn that waits for words in it, so its agent is at work until the scenario ends. */
const reading = [{ say: 'Reading the ledger.' }, { steered: 'takes' }, { say: 'It holds.' }] as const

const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true },
  { call: 'GetBoard', with: { projectId: '$books.id' }, during: true },
  { call: 'GetHome', during: true },
]

const RESETS = '2026-12-01T09:20:00.000Z'

/** Its first step held for a reset twenty minutes on, as one nearly out is where the project waits, and its card written so. */
const held: ReadonlyArray<Step> = [
  {
    beside: [
      {
        last: 'node_attempts',
        set: {
          hold_reason: 'usage_limit',
          output: { heldFor: 'claude-code', until: RESETS, account: null, model: 'small', why: 'waits', choices: [], left: 4 },
        },
      },
    ],
  },
  { call: 'RenameTask', with: { taskId: '$task.id', title: 'Round every amount' } },
]

/** Held as while another agent takes it over: its hold says no why. */
const handedOver: ReadonlyArray<Step> = [
  {
    beside: [
      {
        last: 'node_attempts',
        set: { hold_reason: 'usage_limit', output: { heldFor: 'claude-code', until: RESETS, account: null, model: 'small' } },
      },
    ],
  },
  { call: 'RenameTask', with: { taskId: '$task.id', title: 'Round every amount' } },
]

/** The lead has no agent to start on, and its call says a limit stopped it, which is over at a time. */
export const stoppedByLimit: ReadonlyArray<Step> = [
  ...waiting,
  turned('claude-code', true),
  turned('codex', true),
  { online: true },
  {
    beside: [
      {
        last: 'attention_requests',
        set: {
          payload: {
            step: 'implement',
            why: 'usage_limit',
            detail: null,
            agentId: 'claude-code',
            round: 0,
            open: 0,
            limit: { accountId: null, resetsAt: RESETS, choices: [] },
          },
        },
      },
    ],
  },
  { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown' },
]

const waits: Step = { call: 'AnswerStuck', with: { attentionId: '$shown.attention.0.id', answer: { kind: 'wait' } }, during: true }

const planned = (worksIn: 'checkout' | 'worktree'): Step => ({
  call: 'ChangePlan',
  with: { planId: '$last.plan', steps: [lead], worksIn },
})

/** A file where the project's worktrees go, as what waits starts. */
const inTheWay: ReadonlyArray<Step> = [
  { byHand: [{ erase: '$worktrees/books' }, { write: '$worktrees/books', text: 'in the way\n' }] },
  { online: true },
]

/** Steps held for a reset or for what is in the way on this computer, going on once that is over. */
export const holds: ReadonlyArray<Scenario> = [
  {
    name: 'a step held for a reset goes on at it, on the agent and model it was held for',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [...waiting, ...held, { online: true }, ...looked, minutes(10), ...looked, minutes(15), works, ...looked],
  },
  {
    name: 'a step held for a reset whose agent can’t start at it asks the person',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...waiting,
      ...held,
      turned('claude-code', true),
      turned('codex', true),
      { online: true },
      { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown' },
      ...looked,
      turned('claude-code', false),
      {
        call: 'AnswerStuck',
        with: { attentionId: '$shown.attention.0.id', answer: { kind: 'retry', agentId: 'claude-code' } },
        during: true,
      },
      works,
      ...looked,
    ],
  },
  {
    name: 'a step held for a reset by an earlier Althar, naming no account or model: it goes on at it, as its agent picks',
    seed: 'opened',
    // All but the feed: which step tells of the card is a matter of when it is read again after the hold is written beside.
    compared: ['answers ›', 'database ›', 'disk ›'],
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...waiting,
      {
        beside: [
          {
            last: 'node_attempts',
            set: { hold_reason: 'usage_limit', output: { heldFor: 'claude-code', until: RESETS, why: 'waits', choices: [], left: 4 } },
          },
        ],
      },
      { online: true },
      minutes(10),
      ...looked,
      minutes(15),
      works,
      ...looked,
    ],
  },
  {
    name: 'a step whose wait for a place can’t be read: its plan can’t be changed, and it goes on as after a restart',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...waiting,
      { beside: [{ last: 'node_attempts', set: { output: null } }] },
      // Answered, and nothing changes: only a step that waits to start for the first time has its plan changed.
      planned('checkout'),
      { online: true },
      works,
      ...looked,
    ],
  },
  {
    name: 'a step held as another agent takes it over waits for its time, though the agent it was on is turned off',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...waiting,
      ...handedOver,
      turned('claude-code', true),
      { online: true },
      ...looked,
      minutes(10),
      ...looked,
      minutes(15),
      works,
      ...looked,
    ],
  },
  {
    name: 'a step told to wait for the reset of an account that has room again: it goes on at once',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [...stoppedByLimit, turned('claude-code', false), waits, works, ...looked],
  },
  {
    name: 'a task stopped by a file in the way: once it is gone, it is tried again',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...waiting,
      planned('checkout'),
      planned('worktree'),
      ...inTheWay,
      ...looked,
      // Still there at the first look, and gone by the next.
      { do: 'advance', ms: 35_000 },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { byHand: [{ erase: '$worktrees/books' }] },
      { do: 'advance', ms: 35_000, during: true },
      works,
      ...looked,
    ],
  },
  {
    name: 'two tasks stopped by one file in the way: the one asked about is told to try again, and the other goes on with it',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading, reading] },
    leftAtWork: true,
    steps: [
      ...opened,
      { call: 'SetAgentsAtOnce', with: { count: 1 } },
      { online: false },
      inBooks('Round the amounts', 'one'),
      planned('checkout'),
      planned('worktree'),
      { do: 'advance', ms: 1_000 },
      inBooks('Sort the entries', 'task'),
      planned('checkout'),
      planned('worktree'),
      ...inTheWay,
      { byHand: [{ erase: '$worktrees/books' }] },
      { call: 'GetThread', with: { threadId: '$one.threadId' }, keep: 'shown' },
      {
        call: 'AnswerStuck',
        with: { attentionId: '$shown.attention.0.id', answer: { kind: 'retry', agentId: 'claude-code' } },
        during: true,
      },
      // It is under way before the other is looked at again.
      { do: 'advance', ms: 5_000, during: true },
      { do: 'advance', ms: 5_000, during: true },
      { do: 'advance', ms: 5_000, during: true },
      works,
      // Its place comes with the next that is free.
      ...looked,
      { call: 'SetAgentsAtOnce', with: { count: 2 }, during: true },
      works,
      ...looked,
    ],
  },
]
