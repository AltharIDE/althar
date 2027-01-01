import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import type { ByHand } from '../src/process/home'
import { listed, make, of } from './automations'
import { type Cut, cut, FACTS } from './cutElsewhere'
import { goesOn, looked, MADE, under } from './finishing'
import { BOOKS, opened as books, pair } from './made'
import { CHANGES, changes } from './drafts'
import { at, atWork, commits, folders, models, ran, reached, started } from './pushes'
import { finds, half, passes } from './reviewing'
import { merges, opened as afterMerge, press, works as merging } from './reviewsAfterMerge'
import { coordinator, goesBy, opened, said, type Step, works } from './turns'

/** What became of a review after a merge, and what its task's threads say of it. */
const REVIEWED = ['answers ›', 'database › merge_reviews ', 'database › thread_items ', 'disk ›']
const its = { taskId: '$task.id' }
const reads: Step = { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true }
const board: Step = { call: 'GetBoard', with: { projectId: BOOKS } }
const task: Step = { call: 'CreateTask', with: { projectId: BOOKS, title: 'Round the amounts', repositories: ['ledger'] }, keep: 'task' }
const goal = (control: Readonly<Record<string, unknown>>) =>
  ({ call: 'SetThreadGoal', with: { threadId: '$task.threadId', control } }) as unknown as Step
/** Changes to an issue as an earlier launch left them, being applied. */
const applying = (digit: string) =>
  changes(digit, '$task.threadId', 'lead', [{ comment: 'Done.' }]).map((put) =>
    put.into === 'issue_changes' ? { ...put, row: { ...put.row, state: 'applying' } } : put,
  )
const inWorktree = (repository: string) => `$worktrees/books/round-the-amounts/${repository}`
/** A repository's main branch kept where its remote is too, and following it. */
const followed = (remote: string, repository: string): ReadonlyArray<ByHand> => [
  { git: ['config', 'receive.denyCurrentBranch', 'ignore'], at: `$made.${remote}` },
  { git: ['remote', 'set-url', 'origin', `$made.${remote}`], at: `$made.books/${repository}` },
  { git: ['push', '-q', '--force', '--set-upstream', 'origin', 'main'], at: `$made.books/${repository}` },
]
const factOf = (type: string): Cut => ({ ...FACTS, when: `NEW.type = '${type}'` })

/** Another change of the task, which waits for its first to merge: its folder is gone, so what merged can't be brought into it. */
const waitsForIt: Put = {
  into: 'folders',
  row: {
    id: `ws_${'2'.repeat(32)}`,
    project_id: '$project.id',
    task_id: '$task.id',
    binding_id: { lastOf: 'repository_bindings' },
    device_id: { lastOf: 'devices' },
    access: 'read',
    path: '/nowhere',
    name: 'Receipts',
    base_ref: 'origin/main',
    branch: 'althar/receipts',
    toward: 'main',
    waits_for: { lastOf: 'folders' },
    state: 'away',
    created_at: at,
  },
}

/** What settles, goes and carries on beside the rest, each but for one write, and pressed again. */
export const cutLater: ReadonlyArray<Scenario> = [
  {
    name: 'a task holding commits for Ship, settled but for letting go of them: it is settled whole once it is pressed again',
    seed: 'fresh',
    folders,
    // Its hold is put in the store by hand, which the TypeScript's card hears of only as its task is next written.
    compared: ['answers', 'database › tasks ', 'database › folders ', 'database › record_events '],
    steps: [
      ...atWork,
      { beside: [{ last: 'folders', set: { held_at: '2026-12-01T09:00:00.000Z' } }] },
      ...cut({ call: 'AbandonTask', with: its }, factOf('folder.hold_left'), [reads]),
    ],
  },
  {
    name: 'a goal set and cleared, each but for one write, and pressed again',
    seed: 'opened',
    folders: pair,
    steps: [
      ...books,
      task,
      ...cut(goal({ action: 'set', objective: 'Every amount in whole cents' }), { refuses: 'INSERT', of: 'thread_goals' }, [reads]),
      ...cut(goal({ action: 'clear' }), { refuses: 'UPDATE', of: 'thread_goals' }, [reads]),
    ],
  },
  {
    name: 'a project removed but for one write, and removed again',
    seed: 'opened',
    folders: pair,
    steps: [
      ...books,
      task,
      ...cut({ call: 'RemoveProject', with: { projectId: BOOKS } }, factOf('project.removed'), [{ call: 'ListProjects' }]),
      board,
    ],
  },
  {
    name: 'a settled task’s folder removed but for one write, and removed again',
    seed: 'opened',
    folders: pair,
    steps: [
      ...books,
      task,
      { call: 'AbandonTask', with: its },
      { beside: [{ refuses: 'UPDATE', of: 'folders' }] },
      { call: 'RemoveTaskFolder', with: { ...its, seen: null } },
      { call: 'GetTaskFolders' },
      { beside: [{ takes: 'folders' }] },
      { call: 'RemoveTaskFolder', with: { ...its, seen: null } },
      { call: 'GetTaskFolders' },
      ...cut({ call: 'ReopenTask', with: its }, { refuses: 'UPDATE', of: 'folders' }, [reads, board]),
    ],
  },
  {
    name: 'the coordinator handed to another agent but for one write, and handed over again',
    seed: 'opened',
    turns: { coordinator: [[{ say: 'The ledger balances.' }], [{ say: 'It does.' }]] },
    steps: [
      ...opened,
      { call: 'StartSession', with: { threadId: coordinator, agentId: 'claude-code' } },
      said('Does it balance?'),
      goesBy,
      ...cut({ call: 'SwitchAgent', with: { threadId: coordinator, agentId: 'codex', body: 'Do you agree?' } }, FACTS, [goesBy]),
      goesBy,
    ],
  },
  {
    name: 'an automation run now but for one write, and run again',
    seed: 'opened',
    steps: [
      ...opened,
      make(),
      listed,
      ...cut(of('RunAutomationNow'), { refuses: 'INSERT', of: 'automation_occurrences' }, [
        goesBy,
        { call: 'GetAutomation', with: { automationId: '$all.automations.0.id' } },
      ]),
      goesBy,
    ],
  },
  {
    name: 'a step whose service is back, its lead told so but for one write: the person is asked, and it goes on as they say',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ fail: 'service' }], [{ say: 'Reading.' }, { steered: 'takes' }]] },
    leftAtWork: true,
    steps: [
      ...under(['ledger']),
      { beside: [{ refuses: 'INSERT', of: 'thread_items', when: "NEW.content LIKE '%The connection is back%'" }], during: true },
      ...goesOn(6),
      { recorded: { last: 'attention_requests', says: { state: 'open' } }, during: true },
      { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown', during: true },
      { beside: [{ takes: 'thread_items' }], during: true },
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
    name: 'what a review after a merge found, left but for its line, and left again',
    seed: 'opened',
    folders,
    compared: REVIEWED,
    looksInOwnTime: true,
    turns: { lead: [merging], reviewer: [finds(half)] },
    steps: [
      ...afterMerge,
      ...merges,
      ...goesOn(8),
      { beside: [{ refuses: 'INSERT', of: 'thread_items', when: "NEW.content LIKE '%Left the 1 finding%'" }], during: true },
      press('LeaveAfterMerge', { refused: true }),
      { beside: [{ takes: 'thread_items' }], during: true },
      press('LeaveAfterMerge'),
      reads,
    ],
  },
  {
    name: 'a reviewer after a merge that couldn’t be reminded to report: its review is started again, and passes',
    seed: 'opened',
    folders,
    compared: REVIEWED,
    looksInOwnTime: true,
    turns: { lead: [merging], reviewer: [[{ say: 'I read it.' }], passes('Each amount is rounded as it says.')] },
    steps: [
      ...afterMerge,
      { beside: [{ refuses: 'INSERT', of: 'user_inputs', when: "NEW.body LIKE '%report_review tool%'" }], during: true },
      ...merges,
      ...goesOn(40),
      { recorded: { last: 'merge_reviews', says: { state: 'clear' } }, during: true },
      reads,
    ],
  },
  {
    name: 'what merged here pushed from two repositories, the second refused: what went up is said, and the rest goes once it can',
    seed: 'opened',
    folders: {
      books: {},
      'books/ledger': { git: 'committed', files: { 'src/one.ts': 'export {}\n' }, remotes: { origin: '$made.first' } },
      'books/reports': { git: 'committed', files: { 'src/two.ts': 'export {}\n' }, remotes: { origin: '$made.second' } },
      first: { git: 'started' },
      second: { git: 'started' },
    },
    steps: [
      ...books,
      { byHand: [...followed('first', 'ledger'), ...followed('second', 'reports')] },
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Round the amounts', repositories: ['ledger', 'reports'] }, keep: 'task' },
      { byHand: [...commits('a.txt', 'one', { at: inWorktree('ledger') }), ...commits('b.txt', 'two', { at: inWorktree('reports') })] },
      { commitAt: inWorktree('ledger'), keep: 'one' },
      { commitAt: inWorktree('reports'), keep: 'two' },
      {
        call: 'MergeHere',
        with: {
          ...its,
          heads: [
            { repository: 'ledger', head: '$one' },
            { repository: 'reports', head: '$two' },
          ],
        },
      },
      { byHand: [{ git: ['config', 'receive.hideRefs', 'refs/heads/main'], at: '$made.second' }] },
      { call: 'PushHere', with: its, refused: true },
      reads,
      { byHand: [{ git: ['config', '--unset-all', 'receive.hideRefs'], at: '$made.second' }] },
      { call: 'PushHere', with: its },
      reads,
    ],
  },
  {
    name: 'two changes to issues Althar closed while applying, one that can’t be settled: the other says so all the same',
    seed: 'fresh',
    folders,
    compared: ['answers ›', 'database › issue_changes ', 'database › record_events '],
    steps: [
      ...atWork,
      { beside: [...applying('5'), ...applying('6')] },
      { beside: [{ refuses: 'UPDATE', of: 'issue_changes', when: `NEW.id = '${CHANGES}'` }] },
      { relaunch: 'quit' },
      { recorded: { last: 'issue_changes', says: { state: 'failed' } } },
      reads,
    ],
  },
  {
    name: 'a change that waited for one that merged, which couldn’t be told so at first: it waits until its thread says so',
    seed: 'fresh',
    folders,
    compared: ['answers ›', 'database › folders ', 'database › thread_items '],
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      { call: 'OpenChange', with: its },
      { beside: [waitsForIt] },
      { beside: [{ refuses: 'INSERT', of: 'thread_items', when: `NEW.content LIKE '%waits no more%'` }] },
      { host: [{ act: 'merge', number: 1 }] },
      { call: 'RefreshTask', with: its },
      reads,
      { beside: [{ takes: 'thread_items' }] },
      { do: 'advance', ms: 120_000 },
      { call: 'RefreshTask', with: its },
      reads,
    ],
  },
  {
    name: 'a task’s work merged here, which its thread couldn’t be told: it is answered as merged',
    seed: 'fresh',
    folders,
    // The Rust keeps the merge marked, and says and settles it at its next start; the TypeScript settles it with no line.
    compared: ['answers ›'],
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      { commitAt: '$worktrees/api/retry-checkout/api', keep: 'one' },
      { beside: [{ refuses: 'INSERT', of: 'thread_items', when: `NEW.content LIKE '%Merged into%'` }] },
      { call: 'MergeHere', with: { ...its, heads: [{ repository: 'api', head: '$one' }] } },
    ],
  },
]
