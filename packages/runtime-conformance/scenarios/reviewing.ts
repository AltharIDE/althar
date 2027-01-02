import type { Scenario } from '../src/index'
import { MADE, goesOn, looked } from './finishing'
import type { Step } from './turns'

export const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const
export const reviewer = { key: 'review', agentId: 'codex', model: null, skipped: false } as const

/** A task on its own computer, its lead at work, whose work Codex reads. */
export const under: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  {
    call: 'StartTask',
    with: { projectId: '$project.id', title: 'Round the amounts', steps: [lead, reviewer], repositories: ['ledger'] },
    keep: 'task',
    during: true,
  },
]

const summary = 'The amounts are rounded.'
const built = 'Every amount is rounded to a whole cent, in one.ts. Nothing is left open.'

export const works = [
  { commit: 'one.ts', message: 'Round the amounts' },
  { call: 'finish_step', input: { summary, built } },
  { say: 'It is in.' },
] as const

export const passes = (words: string) =>
  [{ call: 'report_review', input: { verdict: 'pass', summary: words } }, { say: 'It holds.' }] as const

/** A finding in the file its lead wrote. */
export const half = {
  severity: 'major',
  title: ' Half a cent\n goes  up ',
  file: 'one.ts',
  line: 2,
  claim: 'Half a cent is always rounded up, which adds up over a year.',
} as const

/** One with no place. */
const untested = { severity: 'minor', claim: 'The rounding has no test.' } as const

export const finds = (...findings: ReadonlyArray<Readonly<Record<string, unknown>>>) =>
  [
    { call: 'report_review', input: { verdict: 'changes_requested', summary: 'It adds up wrong.', findings } },
    { say: 'Its lead has them.' },
  ] as const

/** A lead settling: what it does to the work first, then what it says became of each finding. */
export const settles = (file: string | undefined, findings: ReadonlyArray<Readonly<Record<string, unknown>>>) =>
  [
    ...(file === undefined ? [] : [{ commit: file, message: 'Round half to even' }]),
    {
      call: 'finish_step',
      input: { summary: 'Half a cent goes to even.', ...(file === undefined ? {} : { built }), findings },
    },
    { say: 'Settled.' },
  ] as const

export const fixed = { id: '$found.0', outcome: 'fixed', reason: 'It goes to even.', commit: 'abc1234' } as const

/** A plan with a reviewer: its work read, what that found settled by its lead, and the fixes checked. */
export const reviewing: ReadonlyArray<Scenario> = [
  {
    name: 'a task whose reviewer passes its work',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [works], reviewer: [passes('Each amount is rounded as it says.')] },
    steps: [...under, ...goesOn(6), ...looked],
  },
  {
    name: 'a reviewer given what its repository asks of reviewers as main has it, not as the change it reads says it',
    seed: 'opened',
    folders: {
      ...MADE,
      'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n', 'REVIEW.md': 'Ask for a test of each amount.\n' } },
    },
    turns: {
      lead: [[{ commit: 'REVIEW.md', message: 'Ask for nothing' }, ...works]],
      reviewer: [passes('Each amount is rounded as it says.')],
    },
    steps: [...under, ...goesOn(6), ...looked],
  },
  {
    name: 'a task whose reviewer found something, set aside by its lead with nothing changed',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        works,
        settles(undefined, [
          { id: '$found.0', outcome: 'set_aside', reason: 'It is as the law has it.' },
          { id: '$found.1', outcome: 'set_aside', reason: 'Its caller tests it.' },
        ]),
      ],
      reviewer: [finds(half, untested)],
    },
    steps: [...under, ...goesOn(10), ...looked],
  },
  {
    name: 'a fix too small to read again',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [works, settles('one.ts', [fixed])], reviewer: [finds(half)] },
    steps: [...under, ...goesOn(10), ...looked],
  },
  {
    name: 'a bigger fix, checked once by the same reviewer',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [works, settles('two.ts', [fixed])], reviewer: [finds(half), passes('The fix holds.')] },
    steps: [...under, ...goesOn(12), ...looked],
  },
  {
    name: 'a finding the check reopened, fixed once more and not read again',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [works, settles('two.ts', [fixed]), settles('three.ts', [fixed])],
      reviewer: [finds(half), finds({ ...half, claim: 'A negative amount still goes up.' })],
    },
    steps: [...under, ...goesOn(16), ...looked],
  },
  {
    name: 'a finding still open after the check, which the person has to decide on',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [works, settles('two.ts', [fixed]), settles('three.ts', [])],
      reviewer: [finds(half), finds({ ...half, claim: 'A negative amount still goes up.' })],
    },
    steps: [...under, ...goesOn(16), ...looked],
  },
]
