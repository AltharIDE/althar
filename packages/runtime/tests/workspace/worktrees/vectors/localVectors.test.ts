import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { afterAll, vi } from 'vitest'

import { branchName, hasBranch, prepareWorktree, startCommitOf, towardHere, towardIn } from '../../../../src/workspace/projects/projects'
import * as local from '../../../../src/workspace/worktrees/local'
import {
  API,
  API_TREE,
  AT,
  binding,
  commit,
  detached,
  folder,
  functionsOn,
  git,
  id,
  launched,
  looked,
  made,
  onBranch,
  ONE,
  OTHER,
  OTHER_TREE,
  PAY,
  PERSON,
  PROJECT,
  RECORD,
  REPO,
  row,
  step,
  TASK,
  task,
  thread,
  TREE,
  type Within,
} from './recordStage'
import { type Call, type Case, runCase, type Step } from './worktreeStage'

/*
 * Where a task works, on real repositories and a profile's store: its worktree made, the person's checkout taken, given back
 * and moved to and from, kept for the Rust to do the same (apps/runtime/crates/place/tests/worktrees/local_calls.rs).
 */

const asked = vi.hoisted((): Array<ReadonlyArray<string>> => [])

vi.mock('../../../../src/kit/machine/spawner', async (original) => {
  const spawner = await original<typeof import('../../../../src/kit/machine/spawner')>()
  return {
    ...spawner,
    startApart: (command: Parameters<typeof spawner.startApart>[0]) => (asked.push(command.args), spawner.startApart(command)),
  }
})

/** What a case says of a task that is over: whether its thread was told, and who is still at work. */
interface Over {
  readonly told?: boolean
  readonly atWork?: ReadonlyArray<string>
}
const settling = (over: Over) => [() => over.told === true, Effect.succeed(new Set(over.atWork ?? []))] as const
const ids = (spots: ReadonlyArray<local.Spot>) => spots.map((spot) => spot.id)
const other = (spot: local.Spot | null) => (spot === null ? null : { taskId: spot.taskId, title: spot.title })
const folderOf = (task: string, folder: string) =>
  Effect.map(local.spotsOf(task), (spots) => spots.find((spot) => spot.id === folder) as local.Spot)

const functions = (within: Within) => ({
  branchName: (named: string, remotes: ReadonlyArray<string>) => Effect.sync(() => branchName(named, remotes)),
  towardIn: (bound: Parameters<typeof towardIn>[0], asked: string | null) => towardIn(bound, asked),
  hasBranch: (repository: string, branch: string, remote: string, fetch: boolean) => hasBranch(repository, branch, remote, fetch),
  towardHere: (repository: string, branch: string, remote: string) => Effect.as(towardHere(repository, branch, remote), null),
  startCommitOf: (repository: string, base: string, from: string, fetch: boolean) => startCommitOf(repository, base, from, fetch),
  prepareWorktree: (
    repository: string,
    base: string,
    planned: { readonly worktree: string; readonly branch: string },
    from: string,
    plain: boolean,
    fetch: boolean,
  ) => within(prepareWorktree(repository, base, planned, from, plain, fetch)),
  place: (task: string, worksIn: 'worktree' | 'checkout', consents: ReadonlyArray<local.CheckoutConsent>, over: Over) =>
    within(local.place(task, worksIn, consents, ...settling(over))),
  leaveCheckouts: (task: string, waits: boolean) => within(Effect.as(local.leaveCheckouts(task, Effect.succeed(waits)), null)),
  settled: (task: string, folder: string, over: Over) =>
    within(Effect.flatMap(folderOf(task, folder), (spot) => local.giveBackSpot(spot, ...settling(over)))),
  reopened: (task: string, folder: string) =>
    within(
      Effect.as(
        Effect.flatMap(folderOf(task, folder), (spot) => local.reopenedSpot(spot)),
        null,
      ),
    ),
  placeBroughtBack: (task: string) => within(local.placeBroughtBack(task)),
  foldersBackFor: (thread: string) => within(local.foldersBackFor(thread, PERSON as never)),
  moveToLocal: (task: string, change: string | null, consent: local.MoveConsent | null) =>
    within(local.moveToLocal(task, change, consent ?? undefined)),
  moveToWorktree: (task: string, change: string | null) => within(local.moveToWorktree(task, change)),
  waitMove: (task: string, change: string | null, to: 'worktree' | 'checkout', why: string) =>
    within(Effect.as(local.waitMove(task, change, to, why), null)),
  dropMove: (task: string) => within(Effect.as(local.dropMove(task), null)),
  madeHere: (folder: string, path: string) => within(local.madeHere(folder, path)),
  leftIn: (folder: string, path: string) => within(local.leftIn(folder, path)),
  /** What is asked of who holds a checkout here. */
  who: (task: string, repository: string) =>
    within(
      Effect.gen(function* () {
        return {
          holder: other(yield* local.holderOf(repository, task)),
          taken: yield* local.localTakenFor(task),
          held: yield* local.checkoutsHeld,
          holding: yield* local.tasksHolding,
          settled: ids(yield* local.settledHolding),
          inProject: yield* local.localTasksIn(PROJECT),
          local: yield* local.worksLocal(task),
          moving: yield* local.movesWaiting,
        }
      }),
    ),
})

/* ——— The record ——— */

const KEPT: ReadonlyArray<Call> = [
  ...RECORD,
  [
    'rows',
    `SELECT json_array(id, kind, base_ref, returns_to, returned_at IS NOT NULL, toward, moving_to, name) AS row FROM folders ORDER BY id`,
  ],
]
/** A folder planned Local: the person's checkout, not taken yet. */
const planned = (number: number, more = {}, repo = REPO) =>
  folder(number, repo, { kind: 'checkout', state: 'preparing', branched_at: null, ...more })
/** One that was taken, from `main`. */
const taken = (number: number, more = {}, repo = REPO) => folder(number, repo, { kind: 'checkout', returns_to: 'main', ...more })
const two = binding(2, 'api', API)
const place = (over: Over = {}, consents: ReadonlyArray<unknown> = [], task = TASK): Call => ['place', task, 'checkout', consents, over]
const placeApart: Call = ['place', TASK, 'worktree', [], {}]
const giveBack = (over: Over = {}, task = TASK, number = 1): Call => ['settled', task, id('ws', number), over]
const settle = (task = TASK) => launched(`UPDATE tasks SET state = 'done' WHERE id = '${task}'`)
const REMOVED = `UPDATE projects SET archived_at = '${AT}'`
const toLocal = (consent: unknown = null, change: string | null = null): Call => ['moveToLocal', TASK, change, consent]
const toWorktree = (change: string | null = null): Call => ['moveToWorktree', TASK, change]
const write = (path: string, text: string): Step => ['write', path, text]

/* ——— Making one ——— */

const ORIGIN = '<root>/origin.git'
/** The repository with an `origin` that is ahead of it, and a release branch only there. */
const HOSTED: ReadonlyArray<Step> = [
  ...ONE,
  ['keep', 'start', REPO, 'HEAD'],
  git('<root>', 'init', '-q', '--bare', '-b', 'main', ORIGIN),
  git(REPO, 'remote', 'add', 'origin', ORIGIN),
  git(REPO, 'push', '-q', 'origin', 'main'),
  git(REPO, 'switch', '-q', '-c', 'release/0.8'),
  write(`${REPO}/release.md`, 'release\n'),
  ...commit(REPO, 'Release'),
  ['keep', 'release', REPO, 'HEAD'],
  git(REPO, 'push', '-q', 'origin', 'release/0.8'),
  git(REPO, 'switch', '-q', 'main'),
  git(REPO, 'branch', '-q', '-D', 'release/0.8'),
  git(REPO, 'update-ref', '-d', 'refs/remotes/origin/release/0.8'),
]
const bound = (more = {}) => ({ repository: REPO, base: 'main', changeTarget: null, workToward: null, ...more })
const plan = (more = {}) => ({ worktree: TREE, branch: 'althar/pay', ...more })

const MAKING: Readonly<Record<string, Case>> = {
  'a branch as it is named': {
    steps: [],
    calls: [
      ['main', []],
      [' refs/heads/origin/topic ', []],
      ['origin/topic', []],
      ['upstream/topic/one', []],
      ['refs/remotes/base/topic', []],
      ['base/topic', []],
      ['base/topic', ['base']],
      ['refs/remotes/base/origin/topic', []],
      ['refs/remotes//topic', []],
      ['origin/', []],
      ['', []],
    ].map(([named, remotes]): Call => ['branchName', named, remotes]),
  },
  'where it goes: the branch asked for, the project’s, or the default': {
    steps: HOSTED,
    calls: [
      ['towardIn', bound(), 'release/0.8'],
      ['towardIn', bound(), 'origin/main'],
      ['towardIn', bound(), ' '],
      ['towardIn', bound({ workToward: 'release/0.8' }), null],
      ['towardIn', bound({ base: null }), 'main'],
      ['towardIn', bound({ changeTarget: 'upstream' }), 'release/0.8'],
      ['hasBranch', REPO, 'release/0.8', 'origin', false],
      ['hasBranch', REPO, 'release/0.8', 'origin', true],
      ['hasBranch', REPO, 'release/0.8', 'origin', false],
      ['hasBranch', REPO, 'none', 'origin', true],
      ['hasBranch', REPO, 'main', 'nowhere', true],
      ['hasBranch', REPO, 'a..b', 'origin', true],
      ['hasBranch', REPO, '--force', 'origin', true],
      ['towardHere', REPO, 'release/0.8', 'origin'],
      ['towardHere', REPO, 'release/0.8', 'origin'],
      ['towardHere', REPO, 'none', 'origin'],
      ...looked(REPO),
    ],
  },
  'the commit it starts from': {
    steps: HOSTED,
    calls: [
      ['startCommitOf', REPO, 'release/0.8', 'origin', false],
      ['startCommitOf', REPO, 'release/0.8', 'origin', true],
      ['startCommitOf', REPO, 'main', 'origin', false],
      ['startCommitOf', REPO, 'main', 'nowhere', true],
      step('gone', ORIGIN),
      ['startCommitOf', REPO, 'release/0.8', 'origin', true],
      ['startCommitOf', REPO, 'none', 'origin', true],
    ],
  },
  'its worktree, on a branch and with none, each name the next that is free': {
    steps: [...HOSTED, git(REPO, 'branch', 'althar/pay'), write(`${TREE}-2/mine.md`, 'mine\n')],
    calls: [
      launched(),
      ['prepareWorktree', REPO, 'release/0.8', plan(), 'origin', false, true],
      ['prepareWorktree', REPO, 'main', plan(), 'origin', true, false],
      ['prepareWorktree', REPO, 'none', plan(), 'origin', false, true],
      ['prepareWorktree', REPO, 'main', plan({ branch: 'a..b' }), 'origin', false, true],
      ...looked(REPO, `${TREE}-3`, `${TREE}-4`, `${TREE}-2`),
    ],
  },
}

/* ——— Placed as its first step begins ——— */

const seen = (branch: string | null, head: string, number = 1) => ({ spotId: id('ws', number), branch, head })
const MINE: ReadonlyArray<Step> = [
  ...ONE,
  ['keep', 'start', REPO, 'HEAD'],
  git(REPO, 'switch', '-q', '-c', 'mine'),
  write(`${REPO}/mine.md`, 'mine\n'),
  ...commit(REPO, 'Mine'),
  ['keep', 'mine', REPO, 'HEAD'],
]

const PLACES: Readonly<Record<string, Case>> = {
  'takes the checkout, and gives it back once settled, naming what it left': {
    steps: [...ONE, write(`${REPO}/notes.txt`, 'the person’s\n')],
    calls: [
      launched(...PAY, planned(1)),
      ['who', TASK, REPO],
      place(),
      ['who', TASK, REPO],
      ['who', OTHER, REPO],
      ...looked(REPO),
      place(),
      giveBack(),
      step('write', `${REPO}/made.md`, 'made\n'),
      ['madeHere', id('ws', 1), REPO],
      ['leftIn', id('ws', 1), REPO],
      settle(),
      ['who', OTHER, REPO],
      giveBack({ atWork: [TASK] }),
      giveBack(),
      giveBack(),
      ...KEPT,
      ...looked(REPO),
    ],
  },
  'on its own branch from the start, toward a release branch, its name taken': {
    steps: [...HOSTED, git(REPO, 'branch', 'althar/pay')],
    calls: [launched(...PAY, planned(1, { branched_at: AT, toward: 'release/0.8' })), place(), ...KEPT, ...looked(REPO)],
  },
  'taken already, as Althar stopped before it said so': {
    steps: [...ONE, git(REPO, 'switch', '-q', '-c', 'althar/pay')],
    calls: [launched(...PAY, planned(1)), place(), ...KEPT],
  },
  'waits for the task that holds it, and has it once that one is settled': {
    steps: ONE,
    calls: [
      launched(...PAY, task(OTHER, 'other'), thread(2, OTHER), planned(1), planned(2, { task_id: OTHER, branch: 'althar/other' })),
      place({}, [], OTHER),
      place(),
      settle(OTHER),
      place({ atWork: [OTHER] }),
      place(),
      ...KEPT,
      ...looked(REPO),
    ],
  },
  'one checkout, by whatever path another project names it': {
    steps: [...ONE, ['link', '<root>/linked', REPO]],
    calls: [
      launched(
        ...PAY,
        task(OTHER, 'other'),
        thread(2, OTHER),
        ...binding(2, 'linked', '<root>/linked'),
        taken(1),
        planned(2, { task_id: OTHER, binding_id: id('repo', 2), branch: 'althar/other', path: '<root>/linked' }),
      ),
      place({}, [], OTHER),
      ['who', OTHER, '<root>/linked'],
      ['who', OTHER, '/nowhere'],
    ],
  },
  'asks about changes, and waits as answered': {
    steps: [...ONE, write(`${REPO}/README.md`, 'changed\n'), write(`${REPO}/docs/a.md`, 'a\n'), write(`${REPO}/b.md`, 'b\n')],
    calls: [
      launched(...PAY, planned(1)),
      place(),
      place({}, [{ ...seen('elsewhere', 'any'), holdup: 'changes', answer: 'wait' }]),
      place({}, [{ ...seen('main', 'any', 2), holdup: 'changes', answer: 'wait' }]),
      step('git', REPO, 'add', 'README.md'),
      step('git', REPO, 'commit', '-q', '-m', 'Mine'),
      place(),
      ...KEPT,
      ...looked(REPO),
    ],
  },
  'asks in the middle of a merge': {
    steps: [...MINE, git(REPO, 'switch', '-q', 'main'), git(REPO, 'merge', '-q', '--no-ff', '--no-commit', 'mine')],
    calls: [
      launched(...PAY, planned(1)),
      place(),
      place({}, [{ ...seen('main', 'any'), holdup: 'changes', answer: 'wait' }]),
      ...looked(REPO),
    ],
  },
  'asks about a branch of the person’s own, and switches as answered': {
    steps: MINE,
    calls: [
      launched(...PAY, planned(1)),
      place(),
      place({}, [{ ...seen('mine', '<start>'), holdup: 'branch', answer: 'switch' }]),
      place({}, [{ ...seen('mine', '<mine>'), holdup: 'branch', answer: 'switch' }]),
      ...KEPT,
      ...looked(REPO),
      settle(),
      giveBack(),
      ...looked(REPO),
    ],
  },
  'starts from the person’s branch, as answered, and from a commit it is detached at': {
    steps: MINE,
    calls: [launched(...PAY, planned(1)), place({}, [{ ...seen('mine', '<mine>'), holdup: 'branch', answer: 'from_branch' }]), ...KEPT],
  },
  'detached elsewhere, asked by its commit, and given back there': {
    steps: [...MINE, git(REPO, 'switch', '-q', '--detach')],
    calls: [
      launched(...PAY, planned(1)),
      place(),
      place({}, [{ ...seen(null, '<mine>'), holdup: 'branch', answer: 'switch' }]),
      settle(),
      giveBack(),
      ...KEPT,
      ...looked(REPO),
    ],
  },
  'waits over a file git doesn’t track where it starts': {
    steps: [
      ...MINE,
      git(REPO, 'rm', '-q', 'README.md'),
      ...commit(REPO, 'None'),
      write(`${REPO}/README.md`, 'the person’s\n'),
      ['keep', 'none', REPO, 'HEAD'],
    ],
    calls: [
      launched(...PAY, planned(1)),
      place({}, [{ ...seen('mine', '<none>'), holdup: 'branch', answer: 'switch' }]),
      ...KEPT,
      ...looked(REPO),
    ],
  },
  'several repositories: none is taken while one asks': {
    steps: [...ONE, ...made(API), git(API, 'switch', '-q', '-c', 'mine'), ['keep', 'api', API, 'HEAD']],
    calls: [
      launched(...PAY, ...two, planned(1), planned(2, { binding_id: id('repo', 2) }, API)),
      place(),
      ...looked(REPO),
      place({}, [{ ...seen('mine', '<api>', 2), holdup: 'branch', answer: 'switch' }]),
      ...KEPT,
      ...looked(REPO, API),
    ],
  },
  'planned Local, and started in a worktree': {
    steps: HOSTED,
    calls: [
      launched(
        ...PAY,
        ...binding(2, 'api', REPO),
        planned(1, { branched_at: AT, toward: 'release/0.8' }),
        planned(2, { binding_id: id('repo', 2) }),
      ),
      placeApart,
      ...KEPT,
      ...looked(REPO, TREE, API_TREE),
      placeApart,
    ],
  },
  'taken, and moved to a worktree before it starts: its checkout goes back, what the person made there stays': {
    steps: HOSTED,
    calls: [
      launched(...PAY, planned(1)),
      place(),
      step('write', `${REPO}/notes.txt`, 'the person’s\n'),
      ['leaveCheckouts', TASK, false],
      ['who', OTHER, REPO],
      ...looked(REPO),
      ['leaveCheckouts', TASK, true],
      ['who', OTHER, REPO],
      ...KEPT,
      ...looked(REPO, TREE),
      placeApart,
      place(),
      ...KEPT,
      ...looked(REPO, TREE),
    ],
  },
  'taken, and moved to a worktree over changes the person made there: it waits, and takes what they commit': {
    steps: ONE,
    calls: [
      launched(...PAY, planned(1)),
      place(),
      step('write', `${REPO}/README.md`, '# Mine\n'),
      placeApart,
      ['leaveCheckouts', TASK, true],
      ...KEPT,
      ...looked(REPO, TREE),
      ...commit(REPO, 'Mine').map((one) => step(...one)),
      placeApart,
      ...KEPT,
      ...looked(REPO, TREE),
    ],
  },
  'a draft’s worktree goes, unused, as it starts Local': {
    steps: [...ONE, ['keep', 'start', REPO, 'HEAD'], onBranch(TREE, 'althar/pay'), write(`${TREE}/README.md`, '# Meridian\n')],
    calls: [
      launched(...PAY, folder(1, TREE, { base_commit: '<start>', setup: '{"state":"done"}' })),
      place(),
      ...KEPT,
      ...looked(REPO, TREE),
    ],
  },
  'a quick draft’s goes too, and one that isn’t there': {
    steps: [...ONE, ...made(API), ['keep', 'start', REPO, 'HEAD'], detached(TREE)],
    calls: [
      launched(
        ...PAY,
        ...two,
        folder(1, TREE, { base_commit: '<start>', branched_at: null }),
        folder(2, API_TREE, { base_commit: '<start>', binding_id: id('repo', 2) }),
      ),
      place(),
      ...KEPT,
      ...looked(REPO, API, TREE),
    ],
  },
  'one with commits on its branch stays where it works': {
    steps: [
      ...ONE,
      ['keep', 'start', REPO, 'HEAD'],
      onBranch(TREE, 'althar/pay'),
      write(`${TREE}/pay.md`, 'pay\n'),
      ...commit(TREE, 'Pay'),
    ],
    calls: [launched(...PAY, folder(1, TREE, { base_commit: '<start>' })), place(), placeApart, ...KEPT, ...looked(TREE)],
  },
  'one another tool made is never moved': {
    steps: [...HOSTED, onBranch(TREE, 'theirs')],
    calls: [
      launched(...PAY, folder(1, TREE, { base_commit: '<start>', branch: 'theirs', made_by: 'conductor', toward: 'release/0.8' })),
      place(),
      placeApart,
      ...KEPT,
      ...looked(TREE),
    ],
  },
  'pointed at another branch before it starts, its worktree moves there': {
    steps: [
      ...HOSTED,
      onBranch(TREE, 'althar/pay'),
      write(`${TREE}/.gitignore`, '.env\n'),
      git(TREE, 'add', '-A'),
      write(`${TREE}/.env`, 'KEY=1\n'),
    ],
    calls: [
      launched(...PAY, folder(1, TREE, { base_ref: 'origin/main', base_commit: '<start>', toward: 'release/0.8' })),
      placeApart,
      placeApart,
      ...KEPT,
      ...looked(TREE),
    ],
  },
  'one that waited for another moves up to its base, and not over changes there': {
    steps: [...HOSTED, onBranch(TREE, 'althar/pay'), git(REPO, 'push', '-q', '--force', 'origin', '<release>:main')],
    calls: [
      launched(...PAY, folder(1, TREE, { base_ref: 'origin/main', base_commit: '<start>' })),
      placeApart,
      launched(task(OTHER, 'other'), row('task_waits', { task_id: TASK, on_task_id: OTHER, created_at: AT })),
      step('write', `${TREE}/release.md`, 'the person’s\n'),
      placeApart,
      step('gone', `${TREE}/release.md`),
      placeApart,
      ...KEPT,
      ...looked(TREE),
    ],
  },
}

/* ——— Given back ——— */

const TAKEN: ReadonlyArray<Step> = [...ONE, ['keep', 'start', REPO, 'HEAD'], git(REPO, 'switch', '-q', '-c', 'althar/pay')]
const DONE = `UPDATE tasks SET state = 'done'`

const RETURNS: Readonly<Record<string, Case>> = {
  'with changes it stays, said once, and goes back once they are committed': {
    steps: [...TAKEN, write(`${REPO}/README.md`, 'changed\n')],
    calls: [
      launched(...PAY, taken(1), DONE),
      giveBack(),
      giveBack({ told: true }),
      step('git', REPO, 'commit', '-q', '-am', 'Theirs'),
      giveBack(),
      ...KEPT,
      ...looked(REPO),
    ],
  },
  'over a file git doesn’t track it stays': {
    steps: [...TAKEN, git(REPO, 'rm', '-q', 'README.md'), ...commit(REPO, 'None'), write(`${REPO}/README.md`, 'the person’s\n')],
    calls: [launched(...PAY, taken(1), DONE), giveBack(), ...KEPT, ...looked(REPO)],
  },
  'switched by the person, it is left there': {
    steps: [...TAKEN, git(REPO, 'switch', '-q', '-c', 'mine')],
    calls: [launched(...PAY, taken(1), DONE), giveBack(), ...KEPT, ...looked(REPO)],
  },
  'its branch gone, it goes to the default': {
    steps: TAKEN,
    calls: [
      launched(...PAY, taken(1, { returns_to: 'gone' }), `UPDATE tasks SET state = 'abandoned'`),
      giveBack(),
      ...KEPT,
      ...looked(REPO),
    ],
  },
  'a removed project’s goes back, or is let go with its changes': {
    steps: [...TAKEN, write(`${REPO}/README.md`, 'changed\n')],
    calls: [launched(...PAY, taken(1), REMOVED), ['who', TASK, REPO], giveBack(), giveBack(), ...KEPT, ...looked(REPO)],
  },
  'opened again, it carries on in a worktree of its own': {
    steps: [...TAKEN, git(REPO, 'switch', '-q', 'main'), write(`${TREE}/mine.md`, 'mine\n')],
    calls: [
      launched(...PAY, taken(1, { returned_at: AT })),
      ['reopened', TASK, id('ws', 1)],
      ['reopened', TASK, id('ws', 1)],
      ...KEPT,
      ...looked(`${TREE}-2`, TREE),
    ],
  },
  'one whose checkout is still the task’s is left there': {
    steps: TAKEN,
    calls: [launched(...PAY, taken(1)), ['reopened', TASK, id('ws', 1)], ['placeBroughtBack', TASK], ...KEPT],
  },
  'a project brought back: in the checkout still on its branch, else in a worktree': {
    steps: [...TAKEN, ...made(API), git(API, 'branch', 'althar/pay')],
    calls: [
      launched(...PAY, ...two, taken(1, { returned_at: AT }), taken(2, { returned_at: AT, binding_id: id('repo', 2) }, API)),
      ['placeBroughtBack', TASK],
      ['placeBroughtBack', TASK],
      ...KEPT,
      ...looked(REPO, API_TREE),
    ],
  },
  'as an agent starts on it: a folder removed comes back, and one that was Local is placed again': {
    steps: [...ONE, git(REPO, 'branch', 'althar/pay'), ...made(API), git(API, 'branch', 'althar/pay')],
    calls: [
      launched(
        ...PAY,
        ...two,
        task(OTHER, 'other'),
        thread(2, OTHER),
        folder(1, TREE, { state: 'cleaned', cleaned_at: AT }),
        taken(2, { returned_at: AT, binding_id: id('repo', 2) }, API),
      ),
      ['foldersBackFor', id('thr', 1)],
      ['foldersBackFor', id('thr', 1)],
      ['foldersBackFor', id('thr', 2)],
      ['foldersBackFor', id('thr', 9)],
      ...KEPT,
      ...looked(TREE, API_TREE),
    ],
  },
  'a settled one is left as it is': {
    steps: TAKEN,
    calls: [launched(...PAY, taken(1, { returned_at: AT }), DONE), ['placeBroughtBack', TASK], ...KEPT],
  },
}

/* ——— Moved while it runs ——— */

const APART: ReadonlyArray<Step> = [...ONE, ['keep', 'start', REPO, 'HEAD'], onBranch(TREE, 'althar/pay')]
const BOTH: ReadonlyArray<Step> = [...APART, ...made(API), onBranch(API_TREE, 'althar/pay', API)]
const both = [...PAY, ...two, folder(1, TREE), folder(2, API_TREE, { binding_id: id('repo', 2) })]

const MOVES: Readonly<Record<string, Case>> = {
  'to Local, with what it hadn’t committed, and back with what it made': {
    steps: [...APART, write(`${TREE}/pay.md`, 'pay\n'), write(`${REPO}/notes.txt`, 'the person’s\n')],
    calls: [
      launched(...PAY, folder(1, TREE)),
      toLocal(),
      toLocal(),
      ...KEPT,
      ...looked(REPO, TREE),
      step('write', `${REPO}/made *.md`, 'made\n'),
      toWorktree(),
      ...KEPT,
      ...looked(REPO, TREE),
      toWorktree(),
    ],
  },
  'to Local once the checkout’s changes are committed, said once': {
    steps: [...APART, write(`${REPO}/README.md`, 'changed\n')],
    calls: [
      launched(...PAY, folder(1, TREE)),
      toLocal(),
      ['who', TASK, REPO],
      toLocal(),
      step('write', `${REPO}/b.md`, 'b\n'),
      step('git', REPO, 'add', 'b.md'),
      toLocal(),
      ['dropMove', TASK],
      ['dropMove', TASK],
      ...KEPT,
      ...looked(REPO, TREE),
    ],
  },
  'to Local once the task there is done': {
    steps: [...APART, git(REPO, 'switch', '-q', '-c', 'althar/other')],
    calls: [
      launched(...PAY, task(OTHER, 'other'), thread(2, OTHER), folder(1, TREE), taken(2, { task_id: OTHER, branch: 'althar/other' })),
      toLocal(),
      ...KEPT,
    ],
  },
  'to Local off a branch of the person’s own, on their word': {
    steps: [...APART, git(REPO, 'switch', '-q', '-c', 'mine')],
    calls: [
      launched(...PAY, folder(1, TREE)),
      toLocal(),
      toLocal(),
      step('git', REPO, 'commit', '-q', '--allow-empty', '-m', 'More'),
      toLocal({ branch: 'mine', head: '<start>' }),
      step('git', REPO, 'reset', '-q', '--hard', '<start>'),
      toLocal({ branch: 'mine', head: '<start>' }),
      toWorktree(),
      ...KEPT,
      ...looked(REPO, TREE),
    ],
  },
  'to Local from a commit it is detached at': {
    steps: [...APART, git(REPO, 'switch', '-q', '--detach')],
    calls: [launched(...PAY, folder(1, TREE)), toLocal(), toWorktree(), ...KEPT, ...looked(REPO, TREE)],
  },
  'two repositories, each back as it was where git won’t switch the second': {
    steps: [...BOTH, write(`${API_TREE}/new.md`, 'new\n'), ...commit(API_TREE, 'New'), write(`${API}/new.md`, 'the person’s\n')],
    calls: [
      launched(...both),
      toLocal(),
      ...KEPT,
      ...looked(REPO, TREE, API, API_TREE),
      step('gone', `${API}/new.md`),
      toLocal(),
      ...KEPT,
      ...looked(REPO, API, API_TREE),
      toWorktree(),
      ...KEPT,
    ],
  },
  'one change at a time is Local': {
    steps: [...APART, git(REPO, 'worktree', 'add', '-q', '-b', 'althar/next', `${TREE}-althar-next`, 'main')],
    calls: [
      launched(...PAY, folder(1, TREE), folder(2, `${TREE}-althar-next`, { branch: 'althar/next', name: 'next' })),
      toLocal(null, 'next'),
      toLocal(),
      toLocal(null, 'none'),
      toWorktree('next'),
      ...KEPT,
      ...looked(REPO, TREE, `${TREE}-althar-next`),
    ],
  },
  'to a worktree once the checkout’s changes are committed': {
    steps: [...TAKEN, write(`${REPO}/README.md`, 'changed\n')],
    calls: [
      launched(...PAY, taken(1)),
      toWorktree(),
      toWorktree(),
      step('git', REPO, 'commit', '-q', '-am', 'Theirs'),
      toWorktree(),
      ...KEPT,
      ...looked(REPO, TREE),
    ],
  },
  'to a worktree over a file git doesn’t track, and with the person on another branch': {
    steps: [...TAKEN, git(REPO, 'rm', '-q', 'README.md'), ...commit(REPO, 'None'), write(`${REPO}/README.md`, 'the person’s\n')],
    calls: [
      launched(...PAY, taken(1)),
      toWorktree(),
      step('git', REPO, 'switch', '-q', '-c', 'mine'),
      toWorktree(),
      ...KEPT,
      ...looked(REPO, TREE),
    ],
  },
  'beside the folder its first worktree is in': {
    steps: [...TAKEN, ...made(API), onBranch('<root>/chosen/pay/api', 'althar/pay', API)],
    calls: [
      launched(...PAY, ...two, taken(1), folder(2, '<root>/chosen/pay/api', { binding_id: id('repo', 2) })),
      toWorktree(),
      ...KEPT,
      ...looked('<root>/chosen/pay/repo'),
    ],
  },
  'waits for the lead’s turn, and is called off': {
    steps: APART,
    calls: [
      launched(...PAY, folder(1, TREE), folder(2, OTHER_TREE, { branch: 'althar/gone', state: 'cleaned' })),
      ['waitMove', TASK, null, 'checkout', 'Moves once its turn ends.'],
      ['waitMove', TASK, null, 'checkout', 'Moves once its turn ends.'],
      ['who', TASK, REPO],
      ['dropMove', TASK],
      ['who', TASK, REPO],
      ...KEPT,
    ],
  },
  'what is left in a worktree is all of it': {
    steps: [...APART, write(`${TREE}/b.md`, 'b\n'), write(`${TREE}/README.md`, 'changed\n')],
    calls: [
      launched(...PAY, folder(1, TREE)),
      ['leftIn', id('ws', 1), TREE],
      ['madeHere', id('ws', 1), TREE],
      ['leftIn', id('ws', 9), TREE],
    ],
  },
}

// The disk these cases are made on is Unix's: its modes and its links.
describe.skipIf(process.platform === 'win32')('where a task works, held for the Rust', () => {
  const kept = vectors(new URL('../../../../../../apps/runtime/crates/place/tests/vectors/local.json', import.meta.url))
  afterAll(() => kept.kept())
  const cases = Object.entries({ ...MAKING, ...PLACES, ...RETURNS, ...MOVES })

  it('names every function', () => {
    const named = new Set(cases.flatMap(([, one]) => one.calls.map(([fn]) => fn)))
    for (const fn of Object.keys(functions((effect) => effect as never))) assert.isTrue(named.has(fn), fn)
  })

  for (const [name, one] of cases)
    it(name, async () => {
      const on = functionsOn(functions)
      const ran = await runCase(one, asked, on.functions, on.ended)
      assert.deepStrictEqual(on.failed, [])
      kept.vector(name, one, ran)
    })
})
