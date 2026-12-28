import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'
import { afterAll, vi } from 'vitest'

import { type Call, type Case, functions, runCase, type Step } from './worktreeStage'

/*
 * What the worktrees' part of the runtime does to real repositories, kept for the Rust to do the same
 * (apps/runtime/crates/place/tests/worktrees): what a task changed in every way git tells of, the person's checkout taken and
 * given back with work of every kind in it, a worktree removed as it is, moved, locked or deleted by hand, a base found again
 * after a rewrite, and the code an agent names.
 */

const asked = vi.hoisted((): Array<ReadonlyArray<string>> => [])

vi.mock('../../../../src/kit/machine/spawner', async (original) => {
  const spawner = await original<typeof import('../../../../src/kit/machine/spawner')>()
  return {
    ...spawner,
    startApart: (command: Parameters<typeof spawner.startApart>[0]) => (asked.push(command.args), spawner.startApart(command)),
  }
})

const REPO = '<root>/repo'
const git = (...args: ReadonlyArray<string>): Step => ['git', REPO, ...args]
const file = (path: string, text: string): Step => ['write', `${REPO}/${path}`, text]
const committed = (message: string): ReadonlyArray<Step> => [git('add', '-A'), git('commit', '-q', '--allow-empty', '-m', message)]
const START: ReadonlyArray<Step> = [
  ['folder', REPO],
  git('init', '-q', '-b', 'main'),
  git('config', 'maintenance.auto', 'false'),
  file('README.md', '# Meridian\n'),
  file('.gitignore', 'dist/\n*.log\n'),
  ...committed('Start'),
  ['keep', 'start', REPO, 'HEAD'],
]
const numbered = (count: number, end = '\n') => Array.from({ length: count }, (_, at) => `line ${at + 1}${end}`).join('')

/* ——— What a task changed ——— */

/** A task's worktree with a change of every kind: committed, staged, only written, and never added. */
const CHANGED: ReadonlyArray<Step> = [
  ...START,
  file('retry.ts', 'const tries = 3\nconst wait = 100\n\nexport function retry() {\n  return tries\n}\n'),
  file('old.md', '# Notes\n\nKeep these.\nAnd these.\nAnd more.\n'),
  file('docs/moved.txt', numbered(30)),
  file('gone.txt', 'bye\n'),
  file('windows.txt', numbered(20, '\r\n')),
  ['lines', `${REPO}/long.txt`, 21_000, {}],
  file('tail.txt', 'a\nb'),
  file('was a file', 'x\n'),
  file('mode.sh', 'echo\n'),
  file('kept [a].txt', 'same\n'),
  file('kept a.txt', 'other\n'),
  ['bytes', `${REPO}/mark.png`, 'iVBORwAAAAE='],
  ...committed('Before'),
  ['keep', 'base', REPO, 'HEAD'],
  git('switch', '-q', '-c', 'althar/task'),
  file('retry.ts', 'const tries = 5\nconst wait = 250\n\nexport function retry() {\n  return tries * wait\n}\n'),
  git('mv', 'old.md', 'notes.md'),
  git('mv', 'docs/moved.txt', 'docs/there é.txt'),
  file('docs/there é.txt', `first\n${numbered(30)}`),
  ['gone', `${REPO}/gone.txt`],
  file('windows.txt', numbered(20, '\r\n').replace('line 10\r', 'line ten\r')),
  ['lines', `${REPO}/long.txt`, 21_000, { 7: 'line seven\n', 20_000: '' }],
  file('src/added.ts', 'export const added = true\n'),
  ...committed('Change'),
  ['bytes', `${REPO}/mark.png`, 'iVBORwAAAAI='],
  file('tail.txt', 'a\nb\n'),
  file('staged.txt', 'staged\n'),
  git('add', 'staged.txt'),
  file('staged.txt', 'staged\nand written\n'),
  ['gone', `${REPO}/was a file`],
  ['link', `${REPO}/was a file`, 'README.md'],
  ['runs', `${REPO}/mode.sh`],
  file('scratch.md', 'one\ntwo\n'),
  file('empty.txt', ''),
  file('no newline.txt', 'a\nb'),
  file(' leading.txt', 'x\n'),
  file('tab\tand “quotes”.txt', 'x\n'),
  file('-dash.txt', 'x\n'),
  file(':colon.txt', 'x\n'),
  file('kept *.txt', 'new\n'),
  file('dist/built.js', 'ignored\n'),
  ['lines', `${REPO}/new/many.txt`, 4_100, {}],
  ['bytes', `${REPO}/new.bin`, 'AQAC'],
  ['link', `${REPO}/new/link`, '../../out of here'],
  ['bytes', `${REPO}/latin.txt`, Buffer.from([0x63, 0x61, 0x66, 0xe9, 0x0a]).toString('base64')],
]

const DIFFED = [
  'retry.ts',
  'notes.md',
  'old.md',
  'docs/there é.txt',
  'gone.txt',
  'windows.txt',
  'long.txt',
  'tail.txt',
  'was a file',
  'mode.sh',
  'mark.png',
  'staged.txt',
  'src/added.ts',
  'scratch.md',
  'empty.txt',
  'no newline.txt',
  ' leading.txt',
  'tab\tand “quotes”.txt',
  '-dash.txt',
  ':colon.txt',
  'kept *.txt',
  'dist/built.js',
  'new/many.txt',
  'new/link',
  'new.bin',
  'latin.txt',
  'README.md',
  '',
  '/etc/passwd',
  '../out',
  'src/../retry.ts',
  'none.txt',
]

/** Upstream moved on, and the task merged it, or its work landed there as one commit. */
const UPSTREAM: ReadonlyArray<Step> = [
  ...START,
  git('switch', '-q', '-c', 'task'),
  file('a.txt', 'a\n'),
  ...committed('A'),
  ['keep', 'a', REPO, 'HEAD'],
  file('b.txt', 'b\n'),
  ...committed('B'),
  ['keep', 'b', REPO, 'HEAD'],
  git('switch', '-q', 'main'),
  file('theirs.txt', 't\n'),
  ...committed('Theirs'),
  ['keep', 'theirs', REPO, 'HEAD'],
]
const MERGED: ReadonlyArray<Step> = [...UPSTREAM, git('switch', '-q', 'task'), git('merge', '-q', '--no-edit', 'main')]
const SQUASHED: ReadonlyArray<Step> = [
  ...UPSTREAM,
  file('a.txt', 'a\n'),
  file('b.txt', 'b\n'),
  ...committed('A and B, as one'),
  ['keep', 'squash', REPO, 'HEAD'],
  git('switch', '-q', 'task'),
  file('c.txt', 'c\n'),
  ...committed('C'),
]
const TRACKED: ReadonlyArray<Step> = [...MERGED, git('update-ref', 'refs/remotes/origin/main', 'main')]
const bases = (...refs: ReadonlyArray<string>): ReadonlyArray<Call> =>
  refs.flatMap((ref): ReadonlyArray<Call> => [
    ['baseOf', REPO, ref, '<start>'],
    ['baseOf', REPO, ref, '<a>'],
    ['baseOf', REPO, ref, '<theirs>'],
    ['reviewBaseOf', REPO, ref, '<start>'],
    ['reviewBaseOf', REPO, ref, '<a>'],
    ['reviewBaseOf', REPO, ref, '<theirs>'],
    ['reviewBaseOf', REPO, ref, null],
  ])

/* ——— The person's checkout ——— */

const take: Call = ['takeCheckout', REPO, 'althar/x', 'main']
const read: Call = ['readCheckout', REPO]
const seen: Call = ['look', REPO]
/** Another branch with a file main hasn't, a folder of one, and a file main has another text of. */
const OTHER: ReadonlyArray<Step> = [
  ...START,
  git('switch', '-q', '-c', 'mine'),
  file('extra.txt', 'extra\n'),
  file('folder/in.txt', 'in\n'),
  file('README.md', '# Mine\n'),
  ...committed('Mine'),
  ['keep', 'mine', REPO, 'HEAD'],
  git('switch', '-q', 'main'),
]
const CONFLICT: ReadonlyArray<Step> = [
  ...START,
  file('README.md', '# Mine\n'),
  ...committed('Mine'),
  git('switch', '-q', '-c', 'other', '<start>'),
  file('README.md', '# Other\n'),
  ...committed('Other'),
]
const stopped = (...args: ReadonlyArray<string>): Case => ({
  steps: [...CONFLICT, ['git fails', REPO, ...args]],
  calls: [read, ['takeCheckout', REPO, 'althar/x', 'main'], ['giveBack', REPO, 'other', 'main'], seen],
})
/** Taken for a task, then left some way. */
const given = (steps: ReadonlyArray<Step>, back = 'main'): Case => ({
  steps: OTHER,
  calls: [take, ...steps.map((step): Call => ['step', ...step]), ['giveBack', REPO, 'althar/x', back], seen],
})

/* ——— Removing a worktree ——— */

const COPY = '<root>/copy of it'
const WORKTREE: ReadonlyArray<Step> = [...START, git('worktree', 'add', '-q', '-b', 'task', COPY)]
const removed = (steps: ReadonlyArray<Step>): Case => ({
  steps: [...WORKTREE, ...steps],
  calls: [['removeWorktree', REPO, COPY], seen, ['look', '<root>/moved']],
})

/* ——— A base found again ——— */

const recorded = (over: Readonly<Record<string, unknown>> = {}) => ({
  baseCommit: 'f'.repeat(40),
  baseRef: 'origin/main',
  toward: null,
  changeTarget: null,
  ...over,
})
const FORKED: ReadonlyArray<Step> = [
  ...TRACKED,
  git('remote', 'add', 'origin', 'https://github.test/you/web.git'),
  git('remote', 'add', 'upstream', 'https://github.test/meridian/web.git'),
  git('update-ref', 'refs/remotes/upstream/main', '<start>'),
  git('update-ref', 'refs/althar/base/main', '<a>'),
]

/* ——— The code an agent names ——— */

const CODE: ReadonlyArray<Step> = [
  ...START,
  file('src/retry.ts', `export const retryAll = () => 1\n${numbered(40)}`),
  file('src/other/index.ts', 'export interface IndexThing {}\nfunction* walkAll() {}\n'),
  file('src/index.ts', 'import { retryAll } from "./retry"\nclass WalkMore {}\nconst $under_score = 1\n'),
  file('tests/retry.test.ts', 'const retryAll = 2\nconst onlyInTests = 3\n'),
  file('docs/0031-local-tasks.md', '# Local\n\nSee `src/retry.ts:3`.\n'),
  file('docs/plan.md', 'type retryAll = string\n'),
  ['lines', `${REPO}/big.txt`, 120_000, {}],
  ['bytes', `${REPO}/pic.PNG`, 'iVBORwAAAAE='],
  ...committed('Then'),
  ['keep', 'then', REPO, 'HEAD'],
  git('switch', '-q', '-c', 'althar/task'),
  file(
    'src/retry.ts',
    `// A line above\nexport const retryAll = () => 1\n${numbered(40).replace('line 12\n', 'line twelve\n').replace('line 30\n', '')}`,
  ),
  ...committed('Now'),
  ['keep', 'now', REPO, 'HEAD'],
  file('.althar/scratch/.gitignore', '*\n'),
  file('.althar/scratch/notes.md', 'note\n'),
  file('.althar/scratch/deep/er/plan.md', 'note\n'),
  file('new file.ts', 'x\n'),
  file('src/fresh.ts', 'export function freshThing() {}\n'),
  file('dist/built.js', 'ignored\n'),
  ['link', `${REPO}/src/out.ts`, '/etc/hostname'],
  ['write', '<root>/outside.ts', 'secret\n'],
  ['link', `${REPO}/src/away.ts`, '../../outside.ts'],
  ['link', `${REPO}/src/within.ts`, 'retry.ts'],
]
const NAMED = [
  'src/retry.ts',
  './src/retry.ts:3',
  'src/retry.ts:12',
  'src/retry.ts:12-14',
  'src/retry.ts#L2-L6',
  'src/retry.ts:31',
  'retry.ts',
  'retry.ts:40.',
  'index.ts',
  'other/index.ts',
  'src/index.ts)',
  'src/none.ts',
  'local-tasks.md',
  'docs/local-tasks.md',
  'docs/0031-local',
  'and/or',
  'a/b/c',
  'src',
  'src/other/',
  'retryAll',
  'retryAll()',
  'onlyInTests',
  'IndexThing',
  'walkAll',
  'WalkMore',
  '$under_score',
  'noSuchThing',
  'const',
  'freshThing',
  'src/fresh.ts',
  'dist/built.js',
  'plan.md',
  '.althar/scratch/notes.md',
  'src/out.ts',
  'src/away.ts',
  'src/within.ts',
  'big.txt:60000',
  'pic.PNG',
  `${REPO}/src/retry.ts:5`,
  '<root>/seen/src/retry.ts',
  '/etc/passwd',
  'new file.ts',
  'https://althar.dev/a.ts',
  '../outside.ts',
  '',
]
const root = (over: Readonly<Record<string, unknown>> = {}) => ({
  slug: 'web',
  name: 'Web',
  branch: 'althar/task',
  path: REPO,
  commit: null,
  base: '<then>',
  within: null,
  seen: ['<root>/seen'],
  editor: REPO,
  ...over,
})
const TASK = { kind: 'task', roots: [root()] }
const NOW = { kind: 'default', roots: [root({ commit: '<now>', base: null, within: 'src' })] }
const SEVERAL = { kind: 'default', roots: [root({ commit: '<now>', base: null }), root({ slug: 'api', commit: '<then>', base: null })] }
/** Said between the two commits: the first was made then, the second a day later. */
const SAID = '2025-10-09T12:00:00.000Z'

const LFS_DIGEST = '4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393'
const BYTES: ReadonlyArray<Step> = [
  ...START,
  file('a.txt', 'hello, bytes\n'),
  file('big.pdf', `version https://git-lfs.github.com/spec/v1\noid sha256:${LFS_DIGEST}\nsize 12345\n`),
  file('gone.pdf', `version https://git-lfs.github.com/spec/v1\noid sha256:${'a'.repeat(64)}\nsize 12345\n`),
  file('dir/in.txt', 'in\n'),
  ['link', `${REPO}/dir/out`, '../../outside.txt'],
  ['link', `${REPO}/dir/within`, '../a.txt'],
  ['write', '<root>/outside.txt', 'outside\n'],
  ...committed('Bytes'),
  file(`.git/lfs/objects/${LFS_DIGEST.slice(0, 2)}/${LFS_DIGEST.slice(2, 4)}/${LFS_DIGEST}`, 'the real one'),
]
const piece = (offset: number, length: number, version?: string) => ({ offset, length, ...(version === undefined ? {} : { version }) })

const CASES: Readonly<Record<string, Case>> = {
  'what a task changed': {
    steps: CHANGED,
    calls: [
      ['changedFiles', REPO, '<base>'],
      ['changedFiles', REPO, 'HEAD'],
      ['changedBetween', REPO, '<base>', 'althar/task'],
      ['changedFiles', REPO, 'no-such-commit'],
      ['changedFiles', '<root>/nowhere', '<base>'],
    ],
  },
  'the diff of each file': {
    steps: CHANGED,
    calls: DIFFED.flatMap((path): ReadonlyArray<Call> => [
      ['fileDiff', REPO, '<base>', path, null],
      ['fileDiff', REPO, '<base>', path, 'althar/task'],
      ['unchangedFileDiff', REPO, path],
    ]),
  },
  'a folder of files nobody has added': {
    steps: [...START, ...Array.from({ length: 60 }, (_, at): Step => file(`out/${String(at).padStart(2, '0')}.txt`, 'x\n'))],
    calls: [['changedFiles', REPO, 'HEAD']],
  },
  'a submodule moved on': {
    steps: [
      ...START,
      git('update-index', '--add', '--cacheinfo', `160000,${'1'.repeat(40)},sub`),
      git('commit', '-q', '-m', 'Sub'),
      git('update-index', '--cacheinfo', `160000,${'2'.repeat(40)},sub`),
    ],
    calls: [
      ['changedFiles', REPO, 'HEAD'],
      ['fileDiff', REPO, 'HEAD', 'sub', null],
      ['filesOf', REPO, 'HEAD'],
    ],
  },
  'where a merged branch starts': { steps: MERGED, calls: bases('main', 'none') },
  'where a branch of its own starts': { steps: [...UPSTREAM, git('switch', '-q', 'task')], calls: bases('main') },
  'where a branch squash-merged starts': {
    steps: SQUASHED,
    calls: [
      ['baseOf', REPO, 'main', '<squash>'],
      ['baseOf', REPO, 'main', '<start>'],
      ['baseOf', REPO, null, '<squash>'],
      ['reviewBaseOf', REPO, 'main', '<squash>'],
      ['reviewBaseOf', REPO, null, '<squash>'],
      ['reviewBaseOf', REPO, null, null],
      ['reviewBaseOf', REPO, 'main', ''],
    ],
  },
  'the branch work goes into': {
    steps: TRACKED,
    calls: [
      ['targetRefOf', REPO, { toward: null, defaultBranch: 'main' }],
      ['targetRefOf', REPO, { toward: 'release', defaultBranch: 'main' }],
    ],
  },
  'a clean checkout taken and given back': given([]),
  'a checkout taken from another branch': {
    steps: [...OTHER, git('switch', '-q', 'mine')],
    calls: [read, take, ['giveBack', REPO, 'althar/x', 'mine'], seen],
  },
  'a detached checkout taken and given back': {
    steps: [...OTHER, git('switch', '-q', '--detach', 'mine')],
    calls: [read, take, ['giveBack', REPO, 'althar/x', '<mine>'], seen],
  },
  'a checkout whose branch names are taken': {
    steps: [...START, git('branch', 'althar/x'), git('branch', 'althar/x-2'), git('update-ref', 'refs/remotes/origin/main', 'main')],
    calls: [['takeCheckout', REPO, 'althar/x', 'origin/main'], ['takeCheckout', REPO, 'althar/y', 'none'], seen],
  },
  'a checkout with work not committed': {
    steps: [...OTHER, file('README.md', '# Being written\n')],
    calls: [read, take, seen],
  },
  'a checkout with work staged alone': {
    steps: [...OTHER, file('README.md', '# Staged\n'), git('add', '-A'), file('README.md', '# Meridian\n')],
    calls: [read, take, seen],
  },
  'a checkout with files git doesn’t track': {
    steps: [...OTHER, file('notes/a b.txt', 'mine\n'), file('é.txt', 'mine\n'), file('dist/x.js', 'built\n'), file('a.log', 'log\n')],
    calls: [read, take, ['giveBack', REPO, 'althar/x', 'main'], seen],
  },
  'a checkout with a file of the person’s in the way': {
    steps: [...OTHER, file('extra.txt', 'the person’s own\n')],
    calls: [
      ['switchRefused', REPO, 'mine'],
      ['switchRefused', REPO, 'main'],
      ['switchRefused', REPO, 'none'],
      ['takeCheckout', REPO, 'althar/x', 'mine'],
      seen,
    ],
  },
  'a checkout with several files of the person’s in the way': {
    steps: [...OTHER, file('extra.txt', 'the person’s own\n'), file('folder/in.txt', 'and this\n')],
    calls: [['switchRefused', REPO, 'mine'], ['takeCheckout', REPO, 'althar/x', 'mine'], seen],
  },
  'a checkout with a folder where a file goes': {
    steps: [...OTHER, file('extra.txt/of mine', 'the person’s own\n')],
    calls: [['switchRefused', REPO, 'mine'], ['takeCheckout', REPO, 'althar/x', 'mine'], seen],
  },
  'a checkout with an ignored file in the way': {
    steps: [
      ...OTHER,
      git('switch', '-q', 'mine'),
      file('a.log', 'theirs\n'),
      git('add', '-f', 'a.log'),
      git('commit', '-q', '-m', 'A log'),
      git('switch', '-q', 'main'),
      file('a.log', 'the person’s own, ignored\n'),
    ],
    calls: [['switchRefused', REPO, 'mine'], ['takeCheckout', REPO, 'althar/x', 'mine'], seen],
  },
  'a checkout in the middle of a merge': stopped('merge', 'main'),
  'a checkout in the middle of a rebase': stopped('rebase', 'main'),
  'a checkout in the middle of a rebase by patches': stopped('rebase', '--apply', 'main'),
  'a checkout in the middle of a cherry-pick': stopped('cherry-pick', 'main'),
  'a checkout in the middle of a revert': stopped('revert', '--no-edit', 'main'),
  'a checkout between the picks of several': {
    steps: [...CONFLICT, ['git fails', REPO, 'cherry-pick', 'main', 'other'], git('add', '-A'), git('commit', '-q', '-m', 'By hand')],
    calls: [read],
  },
  'a checkout with no commit yet': {
    steps: [['folder', REPO], git('init', '-q', '-b', 'main')],
    calls: [read, take],
  },
  'a checkout a lock was left in': {
    steps: [...OTHER, file('.git/index.lock', '')],
    calls: [read, take, seen],
  },
  'given back with work not committed': given([file('README.md', '# Being written\n')]),
  'given back with work committed': given([file('README.md', '# Written\n'), ...committed('Written')]),
  'given back, moved by the person': given([git('switch', '-q', 'mine')]),
  'given back, detached by the person': given([git('switch', '-q', '--detach', 'HEAD')]),
  'given back over a file of the person’s': given([file('extra.txt', 'new, and never added\n')], 'mine'),
  'given back to a branch that is gone': given([git('branch', '-q', '-D', 'mine')], 'mine'),
  'given back to a branch checked out elsewhere': given([git('worktree', 'add', '-q', COPY, 'mine')], 'mine'),
  'a worktree removed': removed([]),
  'a worktree removed with commits of its own': removed([
    ['write', `${COPY}/a.txt`, 'a\n'],
    ['git', COPY, 'add', '-A'],
    ['git', COPY, 'commit', '-q', '-m', 'A'],
  ]),
  'a worktree removed with work not committed': removed([
    ['write', `${COPY}/README.md`, '# Being written\n'],
    ['write', `${COPY}/new.txt`, 'new\n'],
    ['write', `${COPY}/dist/x.js`, 'built\n'],
  ]),
  'a worktree removed while locked': removed([git('worktree', 'lock', '--reason', 'Permission denied; resource busy', COPY)]),
  'a worktree removed that the person moved by hand': removed([['move', COPY, '<root>/moved']]),
  'a worktree removed that git moved': removed([git('worktree', 'move', COPY, '<root>/moved')]),
  'a worktree removed that was deleted by hand': removed([['gone', COPY]]),
  'a folder that isn’t the repository’s': {
    steps: [...START, ['write', `${COPY}/mine.txt`, 'the person’s own\n']],
    calls: [['removeWorktree', REPO, COPY], ['removeWorktree', REPO, REPO], seen],
  },
  'a worktree of another repository': {
    steps: [
      ...START,
      ['git', '<root>', 'clone', '-q', REPO, '<root>/theirs'],
      ['git', '<root>/theirs', 'worktree', 'add', '-q', '-b', 'task', COPY],
    ],
    calls: [
      ['removeWorktree', REPO, COPY],
      ['look', '<root>/theirs'],
    ],
  },
  'a worktree with another folder put in its place': removed([
    ['move', COPY, '<root>/moved'],
    ['write', `${COPY}/mine.txt`, 'the person’s own\n'],
  ]),
  'a base still there': {
    steps: TRACKED,
    calls: [
      ['baseFoundAgain', REPO, recorded({ baseCommit: '<start>' })],
      ['baseFoundAgain', REPO, recorded({ baseCommit: '<start>' }), true],
      ['baseFoundAgain', REPO, recorded({ baseCommit: '<theirs>' }), true],
    ],
  },
  'a base that is gone': {
    steps: TRACKED,
    calls: [
      ['baseFoundAgain', REPO, recorded()],
      ['baseFoundAgain', REPO, recorded({ toward: 'task' })],
      ['baseFoundAgain', REPO, recorded({ toward: 'none' })],
      ['baseFoundAgain', REPO, recorded({ baseRef: null })],
      ['baseFoundAgain', REPO, recorded({ baseRef: 'main' })],
      ['baseFoundAgain', REPO, recorded({ baseRef: null, toward: 'main' })],
      ['baseFoundAgain', '<root>', recorded()],
    ],
  },
  'a base that is gone, in a fork': {
    steps: FORKED,
    calls: [
      ['baseFoundAgain', REPO, recorded()],
      ['baseFoundAgain', REPO, recorded({ changeTarget: 'upstream' })],
      ['baseFoundAgain', REPO, recorded({ changeTarget: 'upstream_branch', baseRef: 'upstream/main' })],
      ['baseFoundAgain', REPO, recorded({ changeTarget: 'fork' })],
    ],
  },
  'a base that is gone, on a branch of no shared history': {
    steps: [...TRACKED, git('switch', '-q', '--orphan', 'alone'), ...committed('Alone')],
    calls: [['baseFoundAgain', REPO, recorded()]],
  },
  'what a review reads': {
    steps: [
      ...START,
      git('worktree', 'add', '-q', '-b', 'task', '<root>/project/task/web'),
      ['write', '<root>/project/task/web/new.txt', 'new\n'],
      ['write', '<root>/project/task/web/README.md', '# Written\n'],
      ['write', '<root>/project/task/web/dist/x.js', 'built\n'],
      ['write', '<root>/project/task/web/.althar/shot.png', 'x'],
    ],
    calls: [
      ['snapshotForReview', '<root>/project/task/web', 0],
      ['look', '<root>/project/.review/task/web'],
      ['step', 'write', '<root>/project/.review/task/web/by the reviewer.txt', 'x\n'],
      ['step', 'write', '<root>/project/.review/task/web/README.md', 'by the reviewer\n'],
      ['step', 'write', '<root>/project/task/web/new.txt', 'newer\n'],
      ['snapshotForReview', '<root>/project/task/web', 1],
      ['look', '<root>/project/.review/task/web'],
      ['look', '<root>/project/task/web'],
    ],
  },
  'what an agent names in a task': {
    steps: CODE,
    calls: [
      ['findCode', TASK, [{ at: null, names: NAMED }]],
      [
        'findCode',
        TASK,
        [
          { at: SAID, names: ['index.ts', 'src/other/none.ts'] },
          { at: null, names: [] },
        ],
      ],
      ['findCode', TASK, []],
    ],
  },
  'what an agent names on the default branch': {
    steps: CODE,
    calls: [
      ['findCode', NOW, [{ at: '2025-10-09T08:53:21.000Z', names: NAMED }]],
      ['findCode', NOW, [{ at: '2020-01-01T00:00:00.000Z', names: NAMED.slice(0, 8) }]],
      [
        'findCode',
        SEVERAL,
        [
          { at: null, names: NAMED },
          { at: SAID, names: ['web/src/retry.ts:12', 'api/src/retry.ts', 'src/retry.ts'] },
        ],
      ],
    ],
  },
  'code read for the window': {
    steps: CODE,
    calls: [
      ...[
        'src/retry.ts',
        'big.txt',
        'pic.PNG',
        'src/away.ts',
        'src/within.ts',
        'dist/built.js',
        '',
        '/etc/passwd',
        '../outside.ts',
        'src',
      ].flatMap((path): ReadonlyArray<Call> => [
        ['readCode', TASK, path, null, null],
        ['readCode', NOW, path, null, 2],
        ['readCode', NOW, path, '<then>', null],
      ]),
      ['readCode', TASK, 'big.txt', null, 60_000],
      ['readCode', TASK, 'big.txt', null, 119_999],
      ['readCode', TASK, 'big.txt', null, 999_999],
      ['readCode', TASK, 'src/retry.ts', '<then>', null],
      ['readCode', NOW, 'src/retry.ts', 'main', null],
      ['readCode', NOW, 'src/retry.ts', 'f'.repeat(40), null],
      ['readCode', SEVERAL, 'api/src/retry.ts', null, null],
      ['readCode', SEVERAL, 'src/retry.ts', null, null],
      ['readCode', SEVERAL, 'api', null, null],
      ...['pic.PNG', 'src/retry.ts', 'none.png', 'src/../pic.PNG', './pic.PNG', 'src//pic.PNG', 'pic'].flatMap(
        (path): ReadonlyArray<Call> => [
          ['readCodeImage', TASK, path],
          ['readCodeImage', NOW, path],
        ],
      ),
      ['namedIn', TASK, `${REPO}/src/retry.ts`],
      ['namedIn', TASK, '<root>/seen/a/b.ts'],
      ['namedIn', TASK, `${REPO}er/a.ts`],
      ['namedIn', TASK, 'src/retry.ts'],
      ['namedIn', SEVERAL, `${REPO}/src/retry.ts`],
    ],
  },
  'a file’s bytes': {
    steps: BYTES,
    calls: [
      ['diskPiece', `${REPO}/a.txt`, [REPO], piece(0, 5)],
      ['diskPiece', `${REPO}/a.txt`, [REPO], piece(5, 500)],
      ['diskPiece', `${REPO}/a.txt`, [REPO], piece(500, 5)],
      ['diskPiece', `${REPO}/a.txt`, [`${REPO}/dir`], piece(0, 5)],
      ['diskPiece', `${REPO}/a.txt`, ['<root>/none', REPO], piece(0, 5)],
      ['diskPiece', `${REPO}/dir`, [REPO], piece(0, 5)],
      ['diskPiece', `${REPO}/dir/out`, [REPO], piece(0, 5)],
      ['diskPiece', `${REPO}/dir/within`, [REPO], piece(0, 5)],
      ['diskPiece', `${REPO}/dir/within`, [`${REPO}/dir`], piece(0, 5)],
      ['diskPiece', `${REPO}/none`, [REPO], piece(0, 5)],
      ['blobPiece', REPO, 'HEAD', 'a.txt', piece(0, 5)],
      ['blobPiece', REPO, 'HEAD', 'a.txt', piece(5, 5, '1b0aba46a7bdbd2f0a0b4f0a1a5a7a0a0a0a0a0a')],
      ['blobPiece', REPO, 'HEAD', 'a.txt', piece(5, 50)],
      ['blobPiece', REPO, 'HEAD', 'big.pdf', piece(0, 50)],
      ['blobPiece', REPO, 'HEAD', 'gone.pdf', piece(0, 50)],
      ...['none', '/a.txt', 'dir/../a.txt', 'dir', '', 'dir//in.txt', './a.txt'].map((path): Call => [
        'blobPiece',
        REPO,
        'HEAD',
        path,
        piece(0, 5),
      ]),
      ['blobPiece', REPO, 'none', 'a.txt', piece(0, 5)],
    ],
  },
}

// The disk these cases are made on is Unix's: its modes, its links, a file and a folder of names Windows won't have.
describe.skipIf(process.platform === 'win32')('worktrees held for the Rust', () => {
  const kept = vectors(new URL('../../../../../../apps/runtime/crates/place/tests/vectors/worktrees.json', import.meta.url))
  afterAll(() => kept.kept())

  it('names every function', () => {
    const named = new Set(Object.values(CASES).flatMap((one) => one.calls.map(([fn]) => fn)))
    for (const fn of Object.keys(functions())) assert.isTrue(named.has(fn), fn)
  })

  for (const [name, one] of Object.entries(CASES))
    it(name, async () => {
      kept.vector(name, one, await runCase(one, asked))
    })
})
