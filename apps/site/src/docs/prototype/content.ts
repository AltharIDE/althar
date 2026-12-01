/*
 * The blocks a docs page is made of, and the longest page written out in
 * full, How a task runs, from the glossary and the workflow engine's
 * architecture (docs/glossary.md, docs/architecture/05-workflow-engine.md,
 * docs/decisions/tasks.md). The other pages are in library.ts.
 *
 * A prototype: delete it once the docs are built (DESIGN.md, Designing).
 */

/* ---- The chapter written out -------------------------------------------- */

import type { Drawing } from './Drawings'

/** The brand pack's framed screens (brand/export/screenshots/framed), as pictures/<name>.webp. */
export type Shot =
  | 'first-run'
  | 'plan'
  | 'project-home'
  | 'project-rules'
  | 'graph'
  | 'review'
  | 'home'
  | 'review-code'
  | 'browser'
  | 'board'
  | 'automations'
  | 'canvas'

export interface Table {
  head: readonly string[]
  rows: readonly (readonly string[])[]
  caption: string
}

export type Block =
  | { p: string }
  | { list: readonly string[] }
  | { steps: readonly string[] }
  | { table: Table }
  | { figure: 'lifecycle'; caption: string }
  | { shot: Shot; caption: string; alt: string }
  | { note: string; tone?: 'info' | 'you' }
  | { code: string }
  | { agents: true }
  | { download: true }
  | { drawing: Drawing; caption: string }

export interface Section {
  id: string
  title: string
  blocks: readonly Block[]
}

const KINDS: Table = {
  caption: 'The kinds of task, read from what a task has',
  head: ['Kind', 'What it is'],
  rows: [
    ['Change', 'Work that ends in a pull request. Every planned task is a change.'],
    ['Review', 'Reads someone else’s pull request, with nothing of its own.'],
    [
      'Quick task',
      'A question, a prototype or a release from this computer, started at once. It becomes a change only when you ask its lead to make it one.',
    ],
  ],
}

export const PARTS_OF_A_TASK: Table = {
  caption: 'A task’s parts',
  head: ['Part', 'What it holds'],
  rows: [
    ['Workspace', 'Where the work happens, its branch, and the branch it works toward.'],
    ['Checked by', 'Who reviews the task’s work, and when.'],
    ['Reviewing', 'Pull requests the task reviews, each with its drafted review.'],
    ['Outputs', 'Pull requests it opened or attached, its issue, its pictures and files.'],
  ],
}

export const SETTLING: Table = {
  caption: 'What a task in Needs you says, and what settles it',
  head: ['It says', 'Which means', 'Settled by'],
  rows: [
    ['Ready to accept', 'The change is done and reviewed.', '**Accept**.'],
    ['Finished', 'A task that isn’t a change is done, with what it handed back.', '**Done**, or **Keep for later**.'],
    [
      'Nothing built',
      'The lead finished without changing anything, often with a decision for you.',
      'Done, or write to the lead to go another way.',
    ],
    ['Stuck', 'The task can’t finish without you.', 'Your answer. The lead carries on where it stopped.'],
  ],
}

export const ACTIONS: Table = {
  caption: 'A task’s actions',
  head: ['Action', 'While', 'What happens'],
  rows: [
    ['Stop the task', 'It runs', 'Every agent on it stops, and its step is cut short. Nothing runs until you resume it.'],
    ['Resume', 'It’s stopped', 'The lead carries on the step it was on, reading what you wrote first.'],
    ['Skip the review', 'A review is still to come', 'It’s ready once the lead is done, unreviewed this time.'],
    ['Follow-up', 'Its plan’s steps are done', 'Write to its lead. The task runs again, and a review follows where the plan has one.'],
    ['Abandon', 'Before it merges', 'Ends the task without its change. Its worktree and branch stay.'],
    ['Reopen', 'It was abandoned', 'It opens on the same worktree and branch, where it was.'],
  ],
}

export const TASKS = {
  slug: 'tasks',
  title: 'How a task runs',
  lede: 'A task is one piece of work with an outcome, usually one change. This chapter follows a task from its plan to the moment it’s settled, and what you can do at each point on the way.',
  sections: [
    {
      id: 'what',
      title: 'What a task is',
      blocks: [
        {
          p: 'A task is a conversation with one agent, its **lead**, and the parts it has taken on. The lead implements the work, runs the task’s steps and answers them. Tasks start from the coordinator, from the board, from the composer, or from another task’s lead.',
        },
        { table: KINDS },
        { p: 'A task’s header lists its parts. Each part has one job, so removing one means one thing.' },
        { table: PARTS_OF_A_TASK },
      ],
    },
    {
      id: 'plan',
      title: 'The plan',
      blocks: [
        {
          p: 'Before a planned task starts, the coordinator proposes its plan as a card in its thread. Until then the task is **Being planned**, and isn’t on the board. The plan says:',
        },
        {
          list: [
            '**Steps**: Implement, then Review, and Verify where the plan has it. Each step reports back to the lead.',
            '**Agents**: the agent and model on each step, from the agents you’ve signed in.',
            '**Works in**: Local, in your own checkout, one task at a time; or Worktree, a folder of its own beside other tasks.',
            '**When the work is done**: for a change, Open a draft PR into the branch it works toward.',
          ],
        },
        {
          p: 'The plan starts by itself when its countdown ends. **Hold** stops the countdown; **Start now** starts it at once. Everything on the card is yours to change until it starts.',
        },
        {
          shot: 'plan',
          caption: 'A plan waiting to start: Opus 5 implements, Codex reviews, and it ends in a draft pull request.',
          alt: 'The coordinator’s plan for a task: Implement with Opus 5, Review with Codex, then Open a draft PR; it starts in 29 seconds, with Hold and Start now',
        },
      ],
    },
    {
      id: 'waiting',
      title: 'Waiting for an agent',
      blocks: [
        {
          p: 'A started task waits in **Up next** until an agent is free. How many work at once is your **Agents at once** setting. While this computer’s memory or CPU allows fewer, Up next says **Held back** and until when; **Start anyway** starts a held task now, with whatever is free.',
        },
      ],
    },
    {
      id: 'running',
      title: 'While it runs',
      blocks: [
        {
          p: 'In **Running**, the lead implements the change in the task’s workspace. The review step’s agent then reviews it and reports its findings to the lead, which settles them, and they go round until the review passes. The task’s card shows the step it’s on.',
        },
        {
          p: 'Write to a running task at any time. What you write waits for the lead’s current turn to end; **Send now** stops the turn to read it.',
        },
        {
          p: 'A task’s **Graph** shows what it went through: a lane for each agent and model, and each step as a card in the order it ran.',
        },
        {
          shot: 'graph',
          caption: 'A task’s graph: implemented, reviewed twice, and a pull request opened.',
          alt: 'A task as a graph, a lane for each agent: implement, review with findings, settle them, review again, and a pull request opened',
        },
      ],
    },
    {
      id: 'wrong',
      title: 'When something goes wrong',
      blocks: [
        { p: 'Before a failing step waits on you, Althar tries to get it through, in this order:' },
        {
          steps: [
            'It retries the step, with the same agent and the same permissions.',
            'It repairs what it can on this computer, and checks again.',
            'It hands the step to another agent, with no more access than the first.',
          ],
        },
        { p: 'Only then does the task wait on you as **Stuck**, with what it tried.' },
        { note: 'There is no Failed status. A stuck task waits until you answer it, and then carries on where it stopped.' },
        {
          p: 'A turn that goes quiet is handled the same way. After 10 minutes with no sign of life, or 20 while a command runs, Althar stops the turn and tells the agent to carry on, naming the command that held it up.',
        },
      ],
    },
    {
      id: 'settling',
      title: 'Needs you, and settling',
      blocks: [
        { p: 'A task that needs a decision moves to **Needs you**: for a permission, a question, Stuck, or work that is done.' },
        { table: SETTLING },
        { note: 'Nothing merges until you accept it, unless the project’s rules say otherwise.', tone: 'you' },
        { figure: 'lifecycle', caption: 'Where a task stands, from its plan to Settled, and what moves it on.' },
      ],
    },
    {
      id: 'course',
      title: 'Changing course',
      blocks: [
        {
          p: 'A task’s menu offers each action only while it applies. A press that no longer applies does nothing, and two presses count as one.',
        },
        { table: ACTIONS },
      ],
    },
  ] satisfies readonly Section[],
  summary: [
    'A task is a conversation with its lead, plus the parts it has taken on.',
    'The plan is yours to change until it starts.',
    'Althar tries three ways before a task waits on you. Nothing is ever Failed.',
    'Nothing merges until you accept it, unless the project’s rules say so.',
    'Stopping, abandoning and reopening keep the task’s work.',
  ],
}

/* ---- The lifecycle, for the figure and the model ------------------------- */

export interface Stage {
  name: string
  /** What the model calls it, for readers who build on Althar. */
  model: string
}

export const STAGES: readonly Stage[] = [
  { name: 'Being planned', model: 'task draft, phase drafting' },
  { name: 'Waiting to start', model: 'task draft, plan proposed or held' },
  { name: 'Up next', model: 'task open, run admitted' },
  { name: 'Running', model: 'task open, run running' },
  { name: 'Needs you', model: 'an attention request, or phase ready' },
  { name: 'Settled', model: 'task done, or abandoned' },
  { name: 'Stopped', model: 'run suspended' },
]

/** The moves between stages, numbered as the figure numbers them. */
export const MOVES: readonly { no: number; from: string; to: string; when: string }[] = [
  { no: 1, from: 'Being planned', to: 'Waiting to start', when: 'The coordinator proposes the plan.' },
  { no: 2, from: 'Waiting to start', to: 'Up next', when: 'The countdown ends, or you press Start now.' },
  { no: 3, from: 'Up next', to: 'Running', when: 'An agent is free, or you press Start anyway.' },
  { no: 4, from: 'Running', to: 'Needs you', when: 'The work is done, or it needs a permission or an answer, or is Stuck.' },
  { no: 5, from: 'Needs you', to: 'Running', when: 'You answer, or ask the lead for a follow-up.' },
  { no: 6, from: 'Needs you', to: 'Settled', when: 'You accept the change, or mark it Done.' },
  { no: 7, from: 'Running', to: 'Stopped', when: 'You stop the task.' },
  { no: 8, from: 'Stopped', to: 'Running', when: 'You resume it, or write to it.' },
]

/** What always holds, whatever a task is doing. */
export const RULES: readonly string[] = [
  'There is no Failed status. A task that can’t finish waits on you as Stuck.',
  'Nothing runs on a stopped task, and nothing waits on you, until it’s resumed.',
  'A plan can change until it starts. A task’s team can change at any time.',
  'A task becomes a change only when you ask for one, and never goes back.',
  'Abandoning keeps the worktree and branch. A merged task can’t be reopened.',
  'Each action applies only where it can. Two presses count as one.',
]
