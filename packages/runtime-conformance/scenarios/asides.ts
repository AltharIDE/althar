import type { Scenario } from '../src/index'
import { goesOn, MADE, reports, under } from './finishing'
import type { Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const
const BOOKS = '$project.id'
/** When a card is read again beside what else goes on is a matter of time: each is compared as it is asked for. */
const APART = ['answers', 'agents', 'database', 'disk'] as const

/** The project alone, with no task of its own yet. */
const opened = under([]).slice(0, 2)

const during = (step: Step): Step => ({ ...step, during: true }) as Step
const waits = { steered: 'takes' } as const
const done = { say: 'Done.' } as const

/** An aside opened with +, with no words yet unless they are said. */
const aside = (keep: string, more: Readonly<Record<string, unknown>> = {}): Step =>
  during({ call: 'StartTask', with: { projectId: BOOKS, title: '', steps: [lead], chat: true, ...more }, keep } as Step)

const works = (title: string, keep: string): Step =>
  during({ call: 'StartTask', with: { projectId: BOOKS, title, steps: [lead], repositories: ['ledger'] }, keep } as Step)

const tells = (to: string, body: string): Step =>
  during({ call: 'Send', with: { threadId: `$${to}.threadId`, body, disposition: 'after_current' } } as Step)
const shelved = (task: string, shelf: 'scratch' | null): Step =>
  during({ call: 'ShelveTask', with: { taskId: `$${task}.id`, shelf } } as Step)
const cleared = (task: string): Step => during({ call: 'MarkTaskDone', with: { taskId: `$${task}.id` } } as Step)

/** Its agent gone with its task, the window starts one as it sends. */
const starts = (to: string): Step => during({ call: 'StartSession', with: { threadId: `$${to}.threadId`, agentId: 'claude-code' } } as Step)

const thread = (of: string): Step => during({ call: 'GetThread', with: { threadId: `$${of}.threadId` } } as Step)
const board: Step = during({ call: 'GetBoard', with: { projectId: BOOKS } })
/** How many agents are at work, and what each project says of its own. */
const counts: ReadonlyArray<Step> = [during({ call: 'GetHome' }), during({ call: 'ListProjects' })]

const refused = { refused: true } as const

/** Asides, which answer beside the tasks at work, and what ends once a task is done. */
export const asides: ReadonlyArray<Scenario> = [
  {
    name: 'an aside opened by the window’s id, its lead waiting for the first words, beside a task at work and one that waits for a place',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      lead: [
        [{ say: 'Rounding.' }, waits],
        [{ say: 'In one.ts and two.ts.' }],
        [
          // It never installs, nor runs what is a task's to run.
          { call: 'install_dependencies', ...refused },
          { call: 'run_project', ...refused },
          { call: 'run_project', input: { branch: 'main' }, ...refused },
          { say: 'Looking.' },
          waits,
        ],
      ],
    },
    leftAtWork: true,
    steps: [
      ...opened,
      { call: 'SetAgentsAtOnce', with: { count: 1 } },
      works('Round it', 'task'),
      ...goesOn(2),
      works('Count it', 'next'),
      aside('aside', { taskId: `task_${'5'.repeat(32)}` }),
      ...goesOn(1),
      // On Scratch from the first, nothing said in it; its lead waits, and nobody is at work in it.
      thread('aside'),
      board,
      ...counts,
      during({ call: 'RenameTask', with: { taskId: '$aside.id', title: 'Where are they?' } }),
      tells('aside', 'Where are they?'),
      ...goesOn(2),
      thread('aside'),
      board,
      during({ call: 'GetCoordinator', with: { projectId: BOOKS } }),
      during({ call: 'RunProject', with: { projectId: BOOKS, taskId: '$aside.id', threadId: '$aside.threadId' }, ...refused }),
      tells('aside', 'Look closer.'),
      ...goesOn(1),
      ...counts,
      // A task now, its lead is among those at work.
      shelved('aside', null),
      ...goesOn(1),
      ...counts,
      thread('aside'),
      board,
      { do: 'advance', ms: 5_000, during: true },
      { app: 'told', during: true },
    ],
  },
  {
    name: 'asides cleared: one as it is made, one whose lead is at work, and one that waits on the person',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      lead: [
        [{ say: 'Looking.' }, waits],
        [{ call: 'wait_for_person', input: { question: 'Which of them?' } }, { say: 'I wait.' }],
      ],
    },
    leftAtWork: true,
    steps: [
      ...opened,
      { online: false },
      aside('made', { description: 'Which retry?', title: 'Which retry?' }),
      cleared('made'),
      { online: true },
      ...goesOn(2),
      thread('made'),
      aside('working', { description: 'Look into it.', title: 'Look into it' }),
      ...goesOn(2),
      thread('working'),
      cleared('working'),
      thread('working'),
      aside('asking', { description: 'Which should it keep?', title: 'Which should it keep?' }),
      ...goesOn(3),
      thread('asking'),
      cleared('asking'),
      thread('asking'),
      board,
      ...counts,
    ],
  },
  {
    name: 'an aside’s brief, light after its session is lost and compacted, and a lead’s whole one once it is a task',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      lead: [
        [{ say: 'In one.ts.' }],
        [{ fail: 'lost' }],
        [{ say: 'And in two.ts.' }],
        // Asked to compact.
        [],
        [{ say: 'As before.' }],
        [{ commit: 'ledger/one.ts', message: 'Round them' }, reports(), done],
        [{ say: 'They pass.' }],
      ],
    },
    steps: [
      ...opened,
      aside('aside', { description: 'Where are they?', title: 'Where are they?' }),
      ...goesOn(3),
      tells('aside', 'And the others?'),
      ...goesOn(12),
      thread('aside'),
      during({ call: 'CompactContext', with: { threadId: '$aside.threadId' } }),
      ...goesOn(2),
      tells('aside', 'And now?'),
      ...goesOn(3),
      shelved('aside', null),
      tells('aside', 'Fix it then.'),
      ...goesOn(6),
      tells('aside', 'And the tests?'),
      ...goesOn(3),
      thread('aside'),
      board,
    ],
  },
  {
    name: 'a task done with what its lead left running, which stops with its agent, and written to after: it ends in Needs you, not done again',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      lead: [
        [{ call: 'finish_step', input: { summary: 'It serves.', built: 'Nothing: it was there.' } }, { serve: true }, done],
        [{ say: 'It did.' }],
        [{ say: 'Still so.' }],
      ],
    },
    steps: [
      ...opened,
      works('Serve it', 'task'),
      ...goesOn(6),
      thread('task'),
      board,
      cleared('task'),
      ...goesOn(2),
      thread('task'),
      board,
      tells('task', 'Did it?'),
      starts('task'),
      ...goesOn(6),
      board,
      during({ call: 'KeepTaskForLater', with: { taskId: '$task.id' } }),
      board,
      tells('task', 'And now?'),
      starts('task'),
      ...goesOn(6),
      board,
      thread('task'),
    ],
  },
]
