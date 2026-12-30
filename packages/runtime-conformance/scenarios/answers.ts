import type { Scenario } from '../src/index'
import type { Step } from './turns'
import { works } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

const listed: Step = { call: 'ListProjects', keep: 'listed' }

const task: Step = {
  call: 'StartTask',
  with: { projectId: '$listed.projects.1.id', title: 'Round the amounts', steps: [lead], repositories: ['ledger'] },
  keep: 'task',
}

const turned = (agentId: 'claude-code' | 'codex', off: boolean): Step => ({ call: 'SetAgentOff', with: { agentId, off } })

const ASKED = '$shown.attention.0.id'

/** A task whose lead has no agent to start on, which the person is asked about. */
const unstarted: ReadonlyArray<Step> = [
  listed,
  { online: false },
  task,
  turned('claude-code', true),
  turned('codex', true),
  { online: true },
  { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown' },
]

const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true },
  { call: 'GetBoard', with: { projectId: '$listed.projects.1.id' }, during: true },
  { call: 'GetHome', during: true },
]

/** A turn that waits for words in it, so its agent is at work until the scenario ends. */
const reading = [{ say: 'Reading the ledger.' }, { steered: 'takes' }, { say: 'It holds.' }] as const

/** A project of the scenario's own, for what the person does in its repository. */
const MADE = { books: {}, 'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n' } } } as const

/** A task in Local there, over the person's own work that isn't committed. */
const overTheirs: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
  { byHand: [{ write: '$made.books/ledger/one.ts', text: 'mine\n' }] },
  { online: false },
  {
    call: 'StartTask',
    with: { projectId: '$books.id', title: 'Round the amounts', steps: [lead], repositories: ['ledger'] },
    keep: 'task',
  },
  { call: 'ChangePlan', with: { planId: '$last.plan', steps: [lead], worksIn: 'checkout' } },
  { online: true },
  { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown' },
]

const inBooks: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true },
  { call: 'GetBoard', with: { projectId: '$books.id' }, during: true },
]

/** A file where the project's worktrees go, so none is made, and gone again. */
const inTheWay: Step = { byHand: [{ erase: '$worktrees/books' }, { write: '$worktrees/books', text: 'in the way\n' }] }
const outOfTheWay: Step = { byHand: [{ erase: '$worktrees/books' }] }

/** A task that took its checkout, and has no agent to start on there; a file is where its worktree would go. */
const stuckInLocal: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
  { online: false },
  {
    call: 'StartTask',
    with: { projectId: '$books.id', title: 'Round the amounts', steps: [lead], repositories: ['ledger'] },
    keep: 'task',
  },
  { call: 'ChangePlan', with: { planId: '$last.plan', steps: [lead], worksIn: 'checkout' } },
  turned('claude-code', true),
  turned('codex', true),
  { online: true },
  { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown' },
  turned('claude-code', false),
  inTheWay,
]
const goesOn: Step = {
  call: 'AnswerStuck',
  with: { attentionId: ASKED, answer: { kind: 'retry', agentId: 'claude-code' } },
  during: true,
}

/** What the person answers where a task needs them: a step that stopped, and the checkout it waits for. */
export const answers: ReadonlyArray<Scenario> = [
  {
    name: 'a step no agent could start on, tried again with none, then on the agent the person picks',
    seed: 'opened',
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...unstarted,
      { call: 'AnswerStuck', with: { attentionId: 'attn_missing', answer: { kind: 'abandon' } }, refused: true },
      { call: 'AnswerStuck', with: { attentionId: ASKED, answer: { kind: 'wait' } }, refused: true },
      { call: 'AnswerCheckout', with: { attentionId: ASKED, answer: 'worktree' }, refused: true },
      {
        call: 'AnswerStuck',
        with: { attentionId: ASKED, answer: { kind: 'retry', agentId: 'claude-code' } },
        command: 'again',
        refused: true,
      },
      {
        call: 'AnswerStuck',
        with: { attentionId: ASKED, answer: { kind: 'retry', agentId: 'claude-code' } },
        command: 'again',
        refused: true,
      },
      ...looked,
      turned('codex', false),
      {
        call: 'AnswerStuck',
        with: { attentionId: ASKED, answer: { kind: 'retry', agentId: 'codex' } },
        as: 'device',
        during: true,
      },
      works,
      ...looked,
    ],
  },
  {
    name: 'a step no agent could start on, told more: its lead starts with the note',
    seed: 'opened',
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...unstarted,
      turned('claude-code', false),
      { call: 'AnswerStuck', with: { attentionId: ASKED, answer: { kind: 'tell', note: 'Keep the cents.' } }, during: true },
      works,
      ...looked,
    ],
  },
  {
    name: 'a step no agent could start on, given up',
    seed: 'opened',
    steps: [
      ...unstarted,
      { call: 'AnswerStuck', with: { attentionId: ASKED, answer: { kind: 'abandon' } }, command: 'enough' },
      { call: 'AnswerStuck', with: { attentionId: ASKED, answer: { kind: 'abandon' } }, command: 'enough' },
      ...looked,
    ],
  },
  {
    name: 'a task in Local over what the person has not committed, told to wait for it: it starts there once it is',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...overTheirs,
      { call: 'AnswerCheckout', with: { attentionId: 'attn_missing', answer: 'wait' }, refused: true },
      { call: 'AnswerCheckout', with: { attentionId: ASKED, answer: 'switch' }, refused: true },
      { call: 'AnswerCheckout', with: { attentionId: ASKED, answer: 'wait' }, command: 'wait' },
      { call: 'AnswerCheckout', with: { attentionId: ASKED, answer: 'wait' }, command: 'wait' },
      { do: 'advance', ms: 5_000 },
      ...inBooks,
      { byHand: [{ git: ['checkout', '-q', '--', 'one.ts'], at: '$made.books/ledger' }] },
      { do: 'advance', ms: 5_000, during: true },
      works,
      ...inBooks,
    ],
  },
  {
    name: 'a task in Local over what the person has not committed, given a worktree by its card',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...overTheirs,
      { call: 'AnswerCheckout', with: { attentionId: ASKED, answer: 'worktree' }, as: 'device', during: true },
      works,
      ...inBooks,
    ],
  },
  {
    name: 'a step whose worktree can’t be made, tried again with the file still in the way: it is asked about again, and starts once the file is gone',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
      { online: false },
      {
        call: 'StartTask',
        with: { projectId: '$books.id', title: 'Round the amounts', steps: [lead], repositories: ['ledger'] },
        keep: 'task',
      },
      { call: 'ChangePlan', with: { planId: '$last.plan', steps: [lead], worksIn: 'checkout' } },
      { call: 'ChangePlan', with: { planId: '$last.plan', steps: [lead], worksIn: 'worktree' } },
      inTheWay,
      { online: true },
      { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown' },
      { call: 'AnswerStuck', with: { attentionId: ASKED, answer: { kind: 'retry', agentId: 'claude-code' } }, refused: true },
      { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown' },
      { call: 'GetBoard', with: { projectId: '$books.id' } },
      outOfTheWay,
      goesOn,
      works,
      ...inBooks,
    ],
  },
  {
    name: 'a checkout given back for a worktree that can’t be made: its lead takes the checkout again, and never starts on the person’s own branch',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...stuckInLocal,
      { call: 'MoveTask', with: { taskId: '$task.id', to: 'worktree' }, refused: true },
      ...inBooks,
      { call: 'MoveTask', with: { taskId: '$task.id', to: 'checkout' }, refused: true },
      goesOn,
      works,
      ...inBooks,
    ],
  },
]
