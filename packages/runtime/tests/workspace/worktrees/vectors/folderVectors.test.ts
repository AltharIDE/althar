import { readFileSync } from 'node:fs'

import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'
import { afterAll, vi } from 'vitest'

import { Instance } from '../../../../src/store/instance/instance'
import * as coordinator from '../../../../src/workspace/worktrees/coordinatorFolder'
import * as otherTasks from '../../../../src/workspace/worktrees/otherTasks'
import { type Call, type Case, type Functions, runCase, type Step } from './worktreeStage'

/*
 * What Althar does with the folders beside a task's own, on real repositories, kept for the Rust to do the same
 * (apps/runtime/crates/place/tests/worktrees): the copies its coordinator reads, made again over whatever was left in
 * them, and another task's change as a lead is told it.
 */

const asked = vi.hoisted((): Array<ReadonlyArray<string>> => [])

vi.mock('../../../../src/kit/machine/spawner', async (original) => {
  const spawner = await original<typeof import('../../../../src/kit/machine/spawner')>()
  return {
    ...spawner,
    startApart: (command: Parameters<typeof spawner.startApart>[0]) => (asked.push(command.args), spawner.startApart(command)),
  }
})

/** A task's change, its places as the record has them. */
const changeOf = (places: ReadonlyArray<unknown>) =>
  otherTasks
    .changeOf('task')
    .pipe(
      Effect.provideService(SqlClient.SqlClient, (() => Effect.succeed(places)) as never),
      Effect.provideService(Instance, { deviceId: 'device' } as never),
    )

const functions: Functions = {
  freshCopy: (repository: string, path: string, base: string, from: string | null, remote: string | null, url?: string | null) =>
    Effect.map(
      coordinator.freshCopy(
        repository,
        path,
        base,
        from ?? undefined,
        remote ?? undefined,
        undefined,
        url === undefined
          ? undefined
          : () => (url === 'fails' ? Effect.fail('no') : Effect.succeed(url === null ? null : { url, header: null })),
      ),
      (made) => ({ ...made, lastFetched: made.lastFetched === null ? null : 'a time' }),
    ),
  copyAt: (repository: string, path: string, commit: string) => Effect.as(coordinator.copyAt(repository, path, commit), null),
  textOf: (path: string) => Effect.sync(() => readFileSync(path, 'utf8')),
  readsOf: (place: Parameters<typeof coordinator.readsOf>[0]) => Effect.sync(() => coordinator.readsOf(place)),
  taskDiff: (places: ReadonlyArray<unknown>, given: { readonly paths?: ReadonlyArray<string>; readonly page?: number }, shown: number) =>
    Effect.gen(function* () {
      const change = yield* changeOf(places)
      const touched = otherTasks.touchedWords(change, shown)
      return { touched, words: yield* otherTasks.diffWords({ slug: 'pay', title: 'Go for payments' }, change, given) }
    }),
  sharedPaths: (mine: ReadonlyArray<unknown>, theirs: ReadonlyArray<unknown>) =>
    Effect.gen(function* () {
      return otherTasks.sharedPaths(yield* changeOf(mine), yield* changeOf(theirs))
    }),
}

/* ——— The coordinator's copies ——— */

const HOST = '<root>/host.git'
const SEED = '<root>/seed'
const REPO = '<root>/repo'
const COPY = '<root>/work/.coordinator/repo'
const MIRROR = '<root>/work/.coordinator-mirrors/repo.git'
const git = (cwd: string, ...args: ReadonlyArray<string>): Step => ['git', cwd, ...args]
const commit = (cwd: string, message: string): ReadonlyArray<Step> => [
  git(cwd, 'add', '-A'),
  git(cwd, 'commit', '-q', '--allow-empty', '-m', message),
]

/** A code host with a branch and a tag the person's clone has yet to fetch. */
const hosted = (...format: ReadonlyArray<string>): ReadonlyArray<Step> => [
  ['folder', '<root>/work/.coordinator'],
  git('<root>', 'init', '-q', '--bare', '-b', 'main', ...format, HOST),
  git('<root>', 'clone', '-q', HOST, SEED),
  ['write', `${SEED}/README.md`, '# Meridian\n'],
  ['write', `${SEED}/.gitignore`, 'node_modules/\n'],
  ['write', `${SEED}/src/a b.ts`, 'export {}\n'],
  ...commit(SEED, 'Start'),
  git(SEED, 'tag', 'v0.1.0'),
  git(SEED, 'push', '-q', 'origin', 'main', 'v0.1.0'),
  git('<root>', 'clone', '-q', HOST, REPO),
  git(REPO, 'config', 'maintenance.auto', 'false'),
  git(SEED, 'switch', '-qc', 'feature/retry'),
  ['write', `${SEED}/retry.ts`, 'export const retry = 3\n'],
  ...commit(SEED, 'Retry'),
  git(SEED, 'tag', 'v0.2.0'),
  git(SEED, 'push', '-q', 'origin', 'feature/retry', 'v0.2.0'),
]
/** The person's own work, beside what the host has. */
const MINE: ReadonlyArray<Step> = [
  ['write', `${REPO}/work.md`, 'not committed\n'],
  git(REPO, 'branch', 'mine'),
  git(REPO, 'commit', '-q', '--allow-empty', '-m', 'Mine'),
]
const AWAY = git(REPO, 'remote', 'set-url', 'origin', '<root>/gone.git')
const fresh = (...more: ReadonlyArray<unknown>): Call => ['freshCopy', REPO, COPY, 'main', MIRROR, null, ...more]
const LOOKED: ReadonlyArray<Call> = [
  ['look', COPY],
  ['look', REPO],
]

/** What an agent may have left where a copy's git folder was, or the copy. */
const left = (steps: ReadonlyArray<Step>): Case => ({
  steps: [...hosted(), ...MINE],
  calls: [fresh(), ...steps.map((step): Call => ['step', ...step]), fresh(), ...LOOKED],
})

const COPIES: Readonly<Record<string, Case>> = {
  'a copy from a mirror, made again over what was written in it': {
    steps: [...hosted(), ...MINE],
    calls: [
      fresh(),
      ...LOOKED,
      ['look', MIRROR],
      ['textOf', `${COPY}/.git/objects/info/alternates`],
      ['textOf', `${MIRROR}/objects/info/alternates`],
      ['step', 'write', `${COPY}/README.md`, 'changed\n'],
      ['step', 'write', `${COPY}/scratch/notes.md`, 'notes\n'],
      ['step', 'write', `${COPY}/node_modules/a.js`, 'installed\n'],
      ['step', 'write', `${COPY}/.git/hooks/post-checkout`, '#!/bin/sh\ntouch ../../left\n'],
      ['step', 'runs', `${COPY}/.git/hooks/post-checkout`],
      ['step', 'git', COPY, 'config', 'core.fsmonitor', 'touch ../../left'],
      ['step', 'git', COPY, 'tag', 'try-1'],
      ['step', 'gone', `${COPY}/src`],
      ['step', 'git', SEED, 'push', '-q', 'origin', 'HEAD:later'],
      fresh(),
      ...LOOKED,
      ['look', MIRROR],
    ],
  },
  'a copy that fetches from the repository itself': {
    steps: [...hosted(), ...MINE],
    calls: [
      ['freshCopy', REPO, COPY, 'main', null, null],
      ...LOOKED,
      ['freshCopy', REPO, COPY, 'feature/retry', null, null],
      ['look', COPY],
    ],
  },
  'a copy at a commit': {
    steps: [...hosted(), ...MINE, ['keep', 'mine', REPO, 'HEAD']],
    calls: [
      ['copyAt', REPO, COPY, '<mine>'],
      ['look', COPY],
      ['copyAt', REPO, COPY, 'f'.repeat(40)],
      ['look', COPY],
    ],
  },
  'a repository with no remote': {
    steps: [...hosted(), ...MINE, git(REPO, 'remote', 'remove', 'origin')],
    calls: [fresh(), ...LOOKED, ['look', MIRROR]],
  },
  'a host that answers no more': {
    steps: [...hosted(), ...MINE],
    calls: [fresh(), ['step', ...AWAY], fresh(), fresh(null), fresh('fails'), ['look', COPY], fresh(HOST), ['look', COPY]],
  },
  'a host never reached': {
    steps: [...hosted(), ...MINE, AWAY],
    calls: [fresh(), ['look', COPY], fresh('<root>/gone.git'), fresh(HOST), ['look', COPY]],
  },
  'a remote never fetched': {
    steps: [...hosted(), ...MINE, git(REPO, 'remote', 'add', 'upstream', '<root>/gone.git')],
    calls: [
      ['freshCopy', REPO, COPY, 'main', MIRROR, 'upstream'],
      ['look', COPY],
      ['look', MIRROR],
    ],
  },
  'a branch nobody has': {
    steps: [...hosted()],
    calls: [
      ['freshCopy', REPO, COPY, 'none', MIRROR, null],
      ['look', COPY],
      ['freshCopy', '<root>/none', COPY, 'main', MIRROR, null],
    ],
  },
  'a repository of SHA-256': {
    steps: hosted('--object-format=sha256'),
    // Its mirror is made of SHA-1, so it can't be fetched into.
    calls: [['freshCopy', REPO, COPY, 'main', null, null], ['freshCopy', REPO, COPY, 'main', null, null], ['look', COPY], fresh()],
  },
  'a repository in a folder with a space': {
    steps: [...hosted(), ['folder', '<root>/a b'], ['move', REPO, '<root>/a b/ré po']],
    calls: [
      ['freshCopy', '<root>/a b/ré po', '<root>/work/.coordinator/ré po', 'main', '<root>/work/.coordinator-mirrors/ré po.git', null],
      ['look', '<root>/work/.coordinator/ré po'],
      ['textOf', '<root>/work/.coordinator/ré po/.git/objects/info/alternates'],
    ],
  },
  'a git file that is empty': left([
    ['gone', `${COPY}/.git`],
    ['write', `${COPY}/.git`, ''],
  ]),
  'a git file naming a worktree that isn’t': left([
    ['gone', `${COPY}/.git`],
    ['write', `${COPY}/.git`, `gitdir: ${REPO}/.git/worktrees/none\n`],
  ]),
  'a git file naming the person’s git folder': left([
    ['gone', `${COPY}/.git`],
    ['write', `${COPY}/.git`, `gitdir: ${REPO}/.git\n`],
  ]),
  'a git folder made a link to the person’s': left([
    ['gone', `${COPY}/.git`],
    ['link', `${COPY}/.git`, `${REPO}/.git`],
  ]),
  'a copy made a link to the person’s checkout': left([
    ['gone', COPY],
    ['link', COPY, REPO],
  ]),
  'a copy made a file': left([
    ['gone', COPY],
    ['write', COPY, 'a file\n'],
  ]),
  'a repository of the agent’s in its copy': left([
    ['folder', `${COPY}/own`],
    git(`${COPY}/own`, 'init', '-q', '-b', 'main'),
    ['write', `${COPY}/own/a.txt`, 'a\n'],
  ]),
  'a copy made as a worktree before': {
    steps: [...hosted(), git(REPO, 'worktree', 'add', '-q', '--detach', COPY, 'main')],
    calls: [fresh(), ...LOOKED],
  },
  'a git file naming a task’s worktree': {
    steps: [...hosted(), git(REPO, 'worktree', 'add', '-q', '-b', 'althar/a', '<root>/work/a', 'main'), ['folder', COPY]],
    calls: [
      ['step', 'write', `${COPY}/.git`, `gitdir: ${REPO}/.git/worktrees/a\n`],
      fresh(),
      ...LOOKED,
      ['look', '<root>/work/a'],
      ['step', 'gone', '<root>/work/a'],
      ['step', 'gone', `${COPY}/.git`],
      ['step', 'write', `${COPY}/.git`, `gitdir: ${REPO}/.git/worktrees/a\n`],
      fresh(),
      ['look', REPO],
    ],
  },
  'a file where the copies go': {
    steps: [...hosted(), ['write', '<root>/blocked', 'Keep this file.\n']],
    calls: [
      ['freshCopy', REPO, '<root>/blocked/copy', 'main', MIRROR, null],
      ['textOf', '<root>/blocked'],
    ],
  },
  'a mirror that can’t borrow': {
    steps: [...hosted(), git('<root>', 'init', '-q', '--bare', MIRROR), ['folder', `${MIRROR}/objects/info/alternates`]],
    calls: [fresh(), ['look', COPY], ['step', 'gone', `${MIRROR}/objects/info/alternates`], fresh(), ['look', COPY]],
  },
  'a kept index git can’t read': {
    steps: hosted(),
    calls: [
      fresh(),
      ['step', 'write', '<root>/work/.coordinator-mirrors/repo.index', 'not an index'],
      ['step', 'write', `${COPY}/README.md`, 'changed\n'],
      fresh(),
      ['look', COPY],
      fresh(),
    ],
  },
  'what the coordinator reads': {
    steps: [
      ['folder', '<root>/home/.bun'],
      ['folder', '<root>/tools/rustup'],
      ['link', '<root>/home/.rustup', '<root>/tools/rustup'],
      ['folder', '<root>/home/.cargo/bin'],
      ['folder', '<root>/keys'],
      ['link', '<root>/home/.ssh', '<root>/keys'],
      ['folder', '<root>/xdg/git'],
    ],
    calls: [undefined, '', '<root>/xdg'].map((xdgConfig): Call => [
      'readsOf',
      {
        home: '<root>/home',
        ...(xdgConfig === undefined ? {} : { xdgConfig }),
        projectFolder: '<root>/work',
        folder: '<root>/work/.coordinator',
        mirrors: '<root>/work/.coordinator-mirrors',
        objects: ['<root>/repo/.git/objects', '<root>/work/.coordinator'],
        repositories: ['<root>/repo'],
      },
    ]),
  },
}

/* ——— Another task's change ——— */

const TASK = '<root>/work/pay'
const numbered = (count: number, name = 'line') => Array.from({ length: count }, (_, at) => `${name} ${at + 1}\n`).join('')
const placed = (more: object = {}) => ({
  slug: 'repo',
  name: 'Meridian',
  path: TASK,
  branch: 'althar/pay',
  baseRef: 'main',
  baseCommit: '<start>',
  toward: null,
  branched: 1,
  kind: null,
  state: 'ready',
  returnedAt: null,
  root: REPO,
  ...more,
})
const started = (repo: string, task: string): ReadonlyArray<Step> => [
  ['folder', repo],
  git(repo, 'init', '-q', '-b', 'main'),
  git(repo, 'config', 'maintenance.auto', 'false'),
  ['write', `${repo}/README.md`, '# Meridian\n'],
  ['write', `${repo}/long.txt`, numbered(40)],
  ['write', `${repo}/.gitignore`, '*.log\n'],
  ...commit(repo, 'Start'),
  git(repo, 'worktree', 'add', '-q', '-b', 'althar/pay', task, 'main'),
]
const WORK: ReadonlyArray<Step> = [
  ...started(REPO, TASK),
  ['keep', 'start', REPO, 'HEAD'],
  ['write', `${TASK}/notes.md`, 'Payments\n'],
  git(TASK, 'mv', 'long.txt', 'longer.txt'),
  ...commit(TASK, 'Notes'),
  ['write', `${TASK}/README.md`, '# Meridian\nPayments run in Go.\n'],
  ['write', `${TASK}/pay/main.go`, 'package main\n'],
  ['write', `${TASK}/a.log`, 'ignored\n'],
  ['write', `${TASK}/empty.txt`, ''],
  ['write', `${TASK}/no end.txt`, 'one\ntwo'],
  ['write', `${TASK}/ünï.txt`, '\n\n'],
  ['bytes', `${TASK}/logo.png`, 'iVBORw0KGgoAAAAN'],
  ['link', `${TASK}/readme`, 'README.md'],
]
const ALL = {}
const diff = (places: ReadonlyArray<object>, given: object = ALL, shown = 6): Call => ['taskDiff', places, given, shown]
const LOCAL = { kind: 'checkout', path: REPO, branch: 'althar/pay' }

const CHANGES: Readonly<Record<string, Case>> = {
  'a task at work in its worktree': {
    steps: WORK,
    calls: [
      diff([placed()]),
      diff([placed()], { paths: ['./pay/main.go', 'go.mod', 'go.mod', '../x'] }, 2),
      diff([placed()], { paths: ['longer.txt'] }, 7),
      diff([placed()], { paths: ['long.txt'] }, 8),
      diff([placed()], { paths: [], page: 9 }),
      diff([placed({ baseRef: null })], { page: 0 }),
      diff([placed({ baseRef: 'gone', toward: 'release/1' })], { page: 1.7 }),
      ['look', TASK],
    ],
  },
  'a task that has yet to change anything': {
    steps: [...started(REPO, TASK), ['keep', 'start', REPO, 'HEAD']],
    calls: [
      diff([]),
      diff([placed()], { paths: ['README.md'] }),
      diff([placed({ baseCommit: null })]),
      diff([placed({ path: '<root>/none', branched: 0 })]),
    ],
  },
  'a task whose folder is gone': {
    steps: [...WORK, ['gone', TASK]],
    calls: [
      diff([placed()]),
      diff([placed({ baseRef: null })]),
      diff([placed({ state: 'cleaned' })]),
      diff([placed({ root: null })]),
      diff([placed({ root: '<root>/none' })]),
      diff([placed({ branch: 'althar/none' })]),
      diff([placed({ kind: 'checkout', root: null })]),
    ],
  },
  'a task’s folder removed by its record alone': {
    steps: WORK,
    calls: [diff([placed({ state: 'cleaned' })])],
  },
  'a Local task': {
    steps: [
      ...started(REPO, TASK),
      ['keep', 'start', REPO, 'HEAD'],
      git(REPO, 'worktree', 'remove', TASK),
      git(REPO, 'switch', '-q', 'althar/pay'),
      ['write', `${REPO}/README.md`, '# Meridian\nLog in with a passkey.\n'],
      ...commit(REPO, 'Passkeys'),
      ['write', `${REPO}/login.ts`, 'export const login = () => {}\n'],
    ],
    calls: [
      diff([placed(LOCAL)]),
      diff([placed({ ...LOCAL, returnedAt: '2026-12-07T09:05:00.000Z' })]),
      diff([placed({ ...LOCAL, state: 'planned' })]),
      ['step', 'git', REPO, 'switch', '-q', 'main'],
      diff([placed(LOCAL)]),
      diff([placed({ ...LOCAL, branched: 0 })]),
    ],
  },
  'a task of several repositories': {
    steps: [
      ...WORK,
      ...started('<root>/api', '<root>/work/api'),
      ['write', '<root>/work/api/README.md', 'Another\n'],
      ['write', '<root>/work/api/new.txt', 'new\n'],
    ],
    calls: [
      diff([placed(), placed({ slug: 'api', name: 'The API', path: '<root>/work/api', root: '<root>/api', toward: 'next' })]),
      diff([placed(), placed({ slug: 'api', name: 'The API', path: '<root>/work/api', root: '<root>/api' })], {
        paths: ['api/new.txt', 'repo/longer.txt', 'README.md'],
      }),
      ['sharedPaths', [placed()], [placed()]],
      ['sharedPaths', [placed()], [placed({ toward: 'next' })]],
      ['sharedPaths', [placed()], [placed({ slug: 'api', path: '<root>/work/api' })]],
      ['sharedPaths', [placed()], [placed({ path: '<root>/work/api' })]],
      [
        'sharedPaths',
        [placed(), placed({ slug: 'api', path: '<root>/work/api' })],
        [placed({ slug: 'api', path: '<root>/work/api' }), placed({ state: 'cleaned', path: '<root>/none' })],
      ],
    ],
  },
  'a change longer than a page': {
    steps: [
      ...started(REPO, TASK),
      ['keep', 'start', REPO, 'HEAD'],
      ['write', `${TASK}/client.ts`, numbered(1500, 'export const n')],
      ['lines', `${TASK}/bundle.js`, 280_000, {}],
    ],
    calls: [...[1, 2, 3, 4].map((page) => diff([placed()], { paths: ['client.ts'], page })), diff([placed()], { paths: ['bundle.js'] })],
  },
  'a change of long lines': {
    steps: [
      ...started(REPO, TASK),
      ['keep', 'start', REPO, 'HEAD'],
      // As long as is shown; one more; and one whose cut falls within a character, all with the plus before them.
      ['write', `${TASK}/a.txt`, `${'a'.repeat(1_999)}\n${'b'.repeat(2_000)}\n${'c'.repeat(1_998)}😀 and on\n`],
      ['write', `${TASK}/b.txt`, `${'ü'.repeat(998)}\n`.repeat(40)],
    ],
    calls: [1, 2, 3].map((page) => diff([placed()], { page })),
  },
  'more files than are listed': {
    steps: [
      ...started(REPO, TASK),
      ['keep', 'start', REPO, 'HEAD'],
      ...Array.from({ length: 203 }, (_, at): Step => ['write', `${TASK}/f/${at}.txt`, `${at}\n`]),
    ],
    calls: [diff([placed()])],
  },
}

// The disk these cases are made on is Unix's: its modes and its links.
describe.skipIf(process.platform === 'win32')('folders beside a task’s own, held for the Rust', () => {
  const kept = vectors(new URL('../../../../../../apps/runtime/crates/place/tests/vectors/folders.json', import.meta.url))
  afterAll(() => kept.kept())
  const cases = Object.entries({ ...COPIES, ...CHANGES })

  it('names every function', () => {
    const named = new Set(cases.flatMap(([, one]) => one.calls.map(([fn]) => fn)))
    for (const fn of Object.keys(functions)) assert.isTrue(named.has(fn), fn)
  })

  for (const [name, one] of cases)
    it(name, async () => {
      kept.vector(name, one, await runCase(one, asked, functions))
    })
})
