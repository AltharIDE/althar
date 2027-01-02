import type { Scenario } from '../src/index'
import { BOOKS, books, LAUNCHES, leads, lookedAt, onWorker, placedAs, RUN, startsHere, THREAD, withWorker } from './workerRuns'

/*
 * A task under way moved between the workspace and a worker (`MoveTaskTo`): its work comes along, and its lead goes on where it runs now.
 */

const WORKER = '$added.workerId'
const NOBODY = `wrk_${'0'.repeat(32)}`
const moves = (to: string, more: Readonly<Record<string, unknown>> = {}) =>
  ({ call: 'MoveTaskTo', with: { taskId: '$task.id', to, ...more } }) as const
const says = (body: string) =>
  ({ call: 'Send', with: { threadId: '$task.threadId', body, disposition: 'after_current' }, during: true }) as const
const ran = { steered: 'takes' } as const
/** Led with no run, so its turns end when they say, and what it does next is what it is told. */
const led = { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' }, during: true } as const
const goesBy = { do: 'advance', ms: 60_000, during: true } as const
/** What waits for the turn's end is looked at again every few seconds. */
const looksAgain = [
  { do: 'advance', ms: 5_000, during: true },
  { do: 'advance', ms: 5_000, during: true },
  { do: 'advance', ms: 5_000, during: true },
] as const
/** What the record keeps is the same: when its card is read again beside what else goes on is a matter of time. */
const compared = ['answers', 'agents', 'database', 'disk'] as const

export const workerMoves: ReadonlyArray<Scenario> = [
  {
    name: 'a task moved to a worker between its lead’s turns, and back with what it did there',
    seed: 'opened',
    compared,
    folders: books,
    turns: {
      lead: [
        [{ commit: 'amount.txt', message: 'Round each amount' }, { say: 'Rounding here.' }, ran],
        [{ commit: 'count.txt', message: 'Count them' }, { say: 'Counted there.' }],
        [{ say: 'Home again.' }],
      ],
    },
    steps: [
      ...withWorker({ codex: ['small'] }),
      { ...moves('workspace'), with: { taskId: `task_${'0'.repeat(32)}`, to: 'workspace' }, refused: true },
      ...placedAs({ steps: [leads('codex')] }),
      led,
      { ...THREAD, until: 'Rounding here.', during: true },
      { ...moves(NOBODY), refused: true, during: true },
      { ...moves(WORKER, { lead: { model: 'large' } }), refused: true, during: true },
      { ...moves('workspace'), during: true },
      { ...moves(WORKER, { lead: { model: 'small', effort: 'high' } }), during: true },
      ...lookedAt,
      // Asked again as it waits, nothing is written again; asked to stay, it is called off; and then asked again.
      { ...moves(WORKER, { lead: { model: 'small', effort: 'high' } }), during: true },
      { ...moves('workspace'), during: true },
      { ...moves(WORKER, { lead: { model: 'small', effort: 'high' } }), during: true },
      { call: 'Interrupt', with: { threadId: '$task.threadId' } },
      ...looksAgain,
      { ...THREAD, until: 'Moved to box' },
      says('Count them too.'),
      goesBy,
      { ...THREAD, until: 'Counted there.' },
      { do: 'advance', ms: 60_000 },
      ...lookedAt,
      moves(WORKER),
      moves('workspace'),
      ...lookedAt,
      // Its agent went with its folder there, so another is started.
      led,
      { ...THREAD, until: 'Home again.' },
      { do: 'advance', ms: 60_000 },
      { call: 'GetWorkers' },
      { call: 'StopSession', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a task moved off its worker at rest, where what it ran stops',
    seed: 'opened',
    compared,
    folders: books,
    turns: { lead: [[{ say: 'Home.' }]] },
    steps: [
      ...onWorker,
      { call: 'RunProject', with: RUN, keep: 'run' },
      { call: 'ReadLaunchOutput', with: { id: '$run.id' }, until: 'ready on' },
      { worker: 'box', does: { commits: { 'amount.txt': 'rounded\n' }, words: 'Round each amount' } },
      moves(WORKER),
      moves('workspace'),
      { worker: 'box', does: 'holds' },
      LAUNCHES,
      THREAD,
      // Its plan has nobody lead it, which no worker takes.
      { ...moves(WORKER), refused: true },
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
      { ...THREAD, until: 'Home.' },
      { do: 'advance', ms: 60_000 },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      { call: 'StopSession', with: { threadId: '$task.threadId' } },
      { call: 'AbandonTask', with: { taskId: '$task.id' } },
      { ...moves(WORKER), refused: true },
    ],
  },
  {
    name: 'a task whose worker is away, which stays there, and moves from its branch as it last came back once that is asked',
    seed: 'opened',
    compared,
    folders: books,
    steps: [
      ...onWorker,
      { call: 'RunProject', with: RUN, keep: 'run' },
      { call: 'ReadLaunchOutput', with: { id: '$run.id' }, until: 'ready on' },
      { worker: 'box', does: { commits: { 'amount.txt': 'rounded\n' }, words: 'Round each amount' } },
      { call: 'PushFromWorker', with: { taskId: '$task.id' } },
      { worker: 'box', does: { commits: { 'amount.txt': 'rounded twice\n' }, words: 'Round each amount twice' } },
      { worker: 'box', does: 'leaves' },
      { call: 'GetWorkers', until: '"connected":false' },
      { ...moves('workspace'), refused: true },
      THREAD,
      moves('workspace', { fromLastTurn: true }),
      THREAD,
      { call: 'GetBoard', with: { projectId: BOOKS } },
      { worker: 'box', does: { connects: {}, works: true } },
      { call: 'GetWorkers', until: '"connected":true' },
      LAUNCHES,
    ],
  },
  {
    name: 'a task whose connected worker can’t send its work, which stays there as it is, and moves once it can',
    seed: 'opened',
    compared,
    folders: books,
    steps: [
      ...onWorker,
      { call: 'RunProject', with: RUN, keep: 'run' },
      { call: 'ReadLaunchOutput', with: { id: '$run.id' }, until: 'ready on' },
      { worker: 'box', does: { commits: { 'amount.txt': 'rounded\n' }, words: 'Round each amount' } },
      { worker: 'box', does: { reads: false } },
      { ...moves('workspace'), refused: true },
      THREAD,
      { call: 'GetBoard', with: { projectId: BOOKS } },
      { worker: 'box', does: { reads: true } },
      moves('workspace'),
      THREAD,
      LAUNCHES,
      { call: 'GetBoard', with: { projectId: BOOKS } },
    ],
  },
  {
    name: 'a move that waits for its lead’s turn to end, given up as its worker went meanwhile, which the thread says',
    seed: 'opened',
    compared,
    folders: books,
    turns: { lead: [[{ say: 'Rounding here.' }, ran]] },
    steps: [
      ...withWorker(),
      ...placedAs({ steps: [leads('codex')] }),
      led,
      { ...THREAD, until: 'Rounding here.', during: true },
      { ...moves(WORKER), during: true },
      { worker: 'box', does: 'leaves', during: true },
      { call: 'GetWorkers', until: '"connected":false', during: true },
      { call: 'Interrupt', with: { threadId: '$task.threadId' } },
      ...looksAgain,
      { ...THREAD, until: 'Didn’t move to box' },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      { call: 'StopSession', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a task that waits here to start, moved to a worker by its run, where it starts',
    seed: 'opened',
    compared,
    folders: books,
    turns: { lead: [[{ say: 'Rounding.' }, ran]] },
    leftAtWork: true,
    steps: [
      ...withWorker({ codex: ['small'] }),
      { online: false },
      startsHere,
      moves(WORKER, { lead: { effort: 'high' } }),
      ...lookedAt,
      { online: true, during: true },
      { ...THREAD, until: 'Rounding.', during: true },
      ...lookedAt,
      { ...moves('workspace'), during: true },
      ...lookedAt,
    ],
  },
  {
    name: 'a task its agents move: its lead to the workspace from its worker, and the coordinator back by the worker’s name',
    seed: 'opened',
    compared,
    folders: books,
    turns: {
      lead: [
        [
          { call: 'change_part', input: { part: 'folder', runs_on: 'box' } },
          { call: 'change_part', input: { part: 'folder', runs_on: 'This workspace' } },
          { say: 'I go home.' },
        ],
        [{ say: 'There.' }],
      ],
      coordinator: [
        [
          { call: 'change_part', input: { part: 'folder', task: 'round-it', runs_on: 'attic' }, refused: true },
          { call: 'change_part', input: { part: 'folder', task: 'round-it', runs_on: 'any free worker' }, refused: true },
          { call: 'change_part', input: { part: 'folder', task: 'round-it', runs_on: 'box', model: 'large' }, refused: true },
          { call: 'change_part', input: { part: 'folder', task: 'round-it', runs_on: ' BOX ' } },
          { say: 'It goes there.' },
        ],
      ],
    },
    steps: [
      ...withWorker({ codex: ['small'] }),
      ...placedAs({ steps: [leads('codex')], workerId: WORKER, runsOn: WORKER }),
      led,
      { ...THREAD, until: 'I go home.', during: true },
      ...looksAgain,
      { ...THREAD, until: 'Moved to this workspace' },
      { call: 'Send', with: { threadId: '$books.coordinatorThreadId', body: 'Put it back.', disposition: 'after_current' }, during: true },
      goesBy,
      { call: 'GetCoordinator', with: { projectId: BOOKS }, until: 'It goes there.' },
      { do: 'advance', ms: 60_000 },
      ...lookedAt,
      // Its agent went with its folder, so another is started there.
      led,
      { ...THREAD, until: 'There.' },
      { do: 'advance', ms: 60_000 },
      { call: 'StopSession', with: { threadId: '$task.threadId' } },
    ],
  },
]
