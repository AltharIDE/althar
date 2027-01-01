import type { Scenario } from '../src/index'
import { finds, fixed, half, passes, reviewer, settles, works } from './reviewing'
import { BOOKS, books, leads, lookedAt, withWorker } from './workerRuns'

/*
 * Who works beside a task's lead on its worker: a reviewer, who reads in a copy of its own there, and the lead's helpers.
 */

const both = withWorker({ codex: [], 'claude-code': [] })
const starts = (steps: ReadonlyArray<ReturnType<typeof leads> | typeof reviewer>) =>
  ({
    call: 'StartTask',
    with: { projectId: BOOKS, title: 'Round it', steps, repositories: ['ledger'], workerId: '$added.workerId' },
    keep: 'task',
    during: true,
  }) as const
const helps = (name: string, more: Readonly<Record<string, boolean>> = {}) =>
  ({ call: 'start_helper', input: { name, brief: 'Say how the amounts are rounded, and write it down.', ...more } }) as const
const goesBy = { do: 'advance', ms: 60_000, during: true } as const
const ran = [{ steered: 'takes' }] as const
/** What the record keeps is the same: when its card is read again beside what else goes on is a matter of time. */
const compared = ['answers', 'agents', 'database', 'disk'] as const

export const workerCrews: ReadonlyArray<Scenario> = [
  {
    name: 'a task on a worker whose reviewer there found something, which its lead fixes there',
    seed: 'opened',
    compared,
    folders: books,
    recordInAnyOrder: true,
    turns: {
      lead: [works, settles('two.ts', [fixed])],
      // What its lead fixed is in the copy it checks: it couldn't be deleted else.
      reviewer: [finds(half), [{ deletes: 'two.ts' }, ...passes('The fix holds.')]],
    },
    steps: [...both, starts([leads('claude-code'), reviewer]), ...Array.from({ length: 12 }, () => goesBy), ...lookedAt],
  },
  {
    name: 'a task on a worker that hasn’t its reviewer’s agent: its work is read on the workspace, which says why, and its lead fixes it there',
    seed: 'opened',
    compared,
    folders: books,
    recordInAnyOrder: true,
    turns: {
      lead: [works, settles('two.ts', [fixed])],
      reviewer: [finds(half), [{ deletes: 'two.ts' }, ...passes('The fix holds.')]],
    },
    steps: [
      ...withWorker({ 'claude-code': [] }),
      starts([leads('claude-code'), reviewer]),
      ...Array.from({ length: 12 }, () => goesBy),
      ...lookedAt,
    ],
  },
  {
    name: 'a helper of a lead on a worker, there beside it, whose result is a new turn of its lead’s',
    seed: 'opened',
    compared,
    folders: books,
    recordInAnyOrder: true,
    turns: {
      lead: [[helps('Rounding'), { say: 'A helper is on it.' }], ran],
      helper: [[{ say: 'They are rounded to the cent.' }]],
    },
    leftAtWork: true,
    steps: [...both, starts([leads('codex')]), goesBy, goesBy, goesBy, ...lookedAt],
  },
  {
    name: 'a helper of a lead on a worker that writes in a copy of its own there, kept as a commit for its lead',
    seed: 'opened',
    compared,
    folders: books,
    recordInAnyOrder: true,
    turns: {
      lead: [[helps('Writes', { writes: true }), { say: 'It is on it.' }], ran],
      helper: [[{ leaves: 'cents.md' }, { say: 'Written.' }]],
    },
    leftAtWork: true,
    steps: [...both, starts([leads('codex')]), goesBy, goesBy, goesBy, ...lookedAt],
  },
]
