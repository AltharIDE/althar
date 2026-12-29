import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'

import { GitFailed } from '../../../../src/kit/errors/errors'
import { type Checkout, holdupOf, isClean, listed, overwrittenBy, untrackedOf } from '../../../../src/workspace/worktrees/checkouts'
import { followLine, looksLikePath, looksLikeSymbol, nearNames, parseName, withinFolder } from '../../../../src/workspace/worktrees/code'
import { changedStretch, parseDiff } from '../../../../src/workspace/worktrees/diffs'
import { evidenceFolderOf, mergeCopyOf, reviewCopyOf } from '../../../../src/workspace/worktrees/reviewCopy'
import { carriedLine, hunksOf } from '../../../../src/workspace/worktrees/taskFindings'
import { seeded, wellFormed } from '../../../kit/git/vectors/hostile'

/*
 * What workspace/worktrees reads of a text by itself: a diff's lines and the stretch of one that differs, where a line went, a
 * name as an agent writes one, and what git says as it refuses a switch. Kept for the Rust to read the same
 * (apps/runtime/crates/place/tests/worktrees), on what they are made for and on pieces of it in any order.
 */

const { below, pick, text, bent } = seeded(20_261_230)
const times = <T>(n: number, make: (at: number) => T) => Array.from({ length: n }, (_, at) => make(at))

const DIFF = [
  '@@ -1,3 +1,4 @@',
  '@@ -10 +12,2 @@ export function retry() {',
  '@@ -0,0 +1 @@',
  '@@ -5,2 +4,0 @@\n',
  '\n+',
  '\n-',
  '\n ',
  '\n\\ No newline at end of file',
  '\ndiff --git a/x b/x',
  '\n--- a/x\n+++ b/x\n',
  'const tries = 3',
  'const tries = 5',
  '100',
  '250',
]
const WHOLE = `diff --git a/r.ts b/r.ts\nindex 1..2 100644\n--- a/r.ts\n+++ b/r.ts\n@@ -1,7 +1,8 @@ class A\n const a = 1\n-const tries = 3\n-const wait = 100\n+const tries = 5\n+const wait = 250\n+const more = 1\n \n export {}\n@@ -20,2 +21 @@\n-gone\n last\n\\ No newline at end of file\n`
const LINES = ['const ', 'tries', ' = ', '3', '5', '100', '10', '0', '(', ')', '  ', 'return ', 'é', '_', 'a', 'ab', ';']
const HUNKS = ['@@ -1,3 +1,4 @@\n', '@@ -5 +6,0 @@ x\n', '@@ -7,0 +8,2 @@\n', '@@ -20,4 +25 @@\n', '-a\n', '+b\n', '\r', '@@ -3 +3 @@']
const NAMES = [
  'src/a.ts',
  'a.ts',
  './',
  '../',
  '/',
  ':12',
  '-30',
  '–30',
  ':0',
  '#L12',
  '-L30',
  '()',
  ')',
  '(',
  'retryAll',
  'RetryAll',
  'snake_case',
  'CONST_CASE',
  '$el',
  'const',
  'foo',
  'https://',
  'C:\\a\\b.ts',
  '.',
  ',',
  ';',
  '...',
  '0031-local.md',
  '.md',
]
const FILES = [
  'docs/0031-local-tasks.md',
  'docs/local-tasks.md',
  'docs/12_local-tasks.txt',
  'src/retry.ts',
  'src/other/retry.ts',
  'tests/retry.test.ts',
  'src/Retry.tsx',
  'a',
  'b.c.d',
  '.env',
  'src/index.ts',
  'lib/index.ts',
  'x/index.ts',
  'y/index.ts',
  'z/index.ts',
]
const REFUSED = [
  'error: The following untracked working tree files would be overwritten by checkout:\n',
  'error: The following untracked working tree files would be removed by merge:\n',
  'error: Updating the following directories would lose untracked files in them:\n',
  '\ta.txt\n',
  '\tb c.txt\n',
  '\tfolder\n',
  '\tfolder/\n',
  '\t\n',
  'Please move or remove them before you switch branches.\n',
  'Aborting',
  '\n',
]
const PATHS = [
  '/a/web',
  '/a/web/',
  '/a/web/src/x.ts',
  '/A/Web/src/x.ts',
  '/a/website/x',
  'C:\\a\\web',
  'c:/A/web\\src\\é.ts',
  'C:\\a\\web\\x',
  '',
]

/** Half of a character JavaScript cuts in two, which no text of the Rust's can hold. */
const halved = (value: unknown) => /\\ud[89a-f]/i.test(JSON.stringify(value))

// Where a copy goes is written with the system's own slashes, and the vectors hold Linux's.
describe.skipIf(process.platform === 'win32')('worktrees’ readers held for the Rust', () => {
  const kept = vectors(new URL('../../../../../../apps/runtime/crates/place/tests/vectors/readers.json', import.meta.url))
  afterAll(() => kept.kept())
  const hold = <T extends ReadonlyArray<unknown>>(name: string, read: (...input: T) => unknown, inputs: ReadonlyArray<Readonly<T>>) =>
    it(name, () => {
      const met = new Set<string>()
      for (const input of inputs) {
        // As the file holds it, so both read the same.
        const given = JSON.parse(JSON.stringify(input, (_, value: unknown) => (typeof value === 'string' ? wellFormed(value) : value))) as T
        const key = JSON.stringify(given)
        if (met.has(key)) continue
        met.add(key)
        const output = read(...given)
        if (!halved(output)) kept.vector(`${name} ${met.size}`, given, output ?? null)
      }
    })

  hold('parseDiff', parseDiff as (text: string, limit?: number) => unknown, [
    [WHOLE],
    [WHOLE, 3],
    ...times(150, (): readonly [string] => [bent(WHOLE, DIFF)]),
    ...times(100, (): readonly [string, number] => [text(DIFF, 20), 1 + below(12)]),
  ])
  hold('changedStretch', changedStretch, [
    ['const wait = 100', 'const wait = 250'],
    ['', ''],
    ['a', ''],
    ['  a', ' a'],
    ...times(250, (): readonly [string, string] => {
      const line = text(LINES, 10)
      return [line, bent(line, LINES)]
    }),
  ])
  hold(
    'hunksOf',
    hunksOf,
    times(60, () => [text(HUNKS, 8)] as const),
  )
  hold(
    'followLine',
    followLine,
    times(150, () => [text(HUNKS, 6), 1 + below(40)] as const),
  )
  hold(
    'carriedLine',
    (diff: string, line: number) => carriedLine(hunksOf(diff), line),
    times(150, () => [text(HUNKS, 6), 1 + below(40)] as const),
  )
  hold('parseName', parseName, [
    ...['src/a.ts:12-30', 'src/a.ts:12:4', 'a.ts#L12-L30', 'a.ts#L3-9', 'a.ts:30-12', 'run()', '(see a.ts)', 'a b', ' a.ts. '].map(
      (name) => [name] as const,
    ),
    ...times(300, () => [text(NAMES, 4)] as const),
  ])
  hold(
    'looksLikePath',
    looksLikePath,
    times(120, () => [text(NAMES, 3)] as const),
  )
  hold(
    'looksLikeSymbol',
    looksLikeSymbol,
    [...NAMES, 'string', 'boolean()', 'aB', 'abcD', 'ab_c', 'Abcd']
      .map((name) => [name] as const)
      .concat(times(120, () => [text(NAMES, 2)])),
  )
  hold(
    'withinFolder',
    withinFolder,
    PATHS.flatMap((folder) => PATHS.flatMap((path) => (['linux', 'win32'] as const).map((system) => [folder, path, system] as const))),
  )
  hold(
    'nearNames',
    nearNames,
    [...FILES, 'docs/local-tasks', 'a/retry', 'index', 'none.md', '99-ret.ts', 'src/', ''].map(
      (path) => [FILES.filter((file) => file !== path), path] as const,
    ),
  )
  hold(
    'untrackedOf',
    untrackedOf,
    times(80, () => [times(below(12), () => pick(['a/1', 'a/2', 'b/x', 'é/x', 'E/x', 'c/d/e', '/x', 'top', 'z']))] as const),
  )
  hold(
    'listed',
    listed,
    times(5, (count) => [times(count, (at) => `f${at}`)] as const),
  )
  hold('overwrittenBy', (stderr: string) => overwrittenBy(new GitFailed({ args: [], cwd: '/', stderr })), [
    [REFUSED.join('')],
    ...times(120, () => [text(REFUSED, 8)] as const),
  ])
  const checkout = (over: Partial<Checkout>): Checkout => ({
    branch: 'main',
    head: 'a'.repeat(40),
    uncommitted: [],
    untracked: ['x'],
    midway: null,
    ...over,
  })
  hold(
    'holdupOf',
    (of: Checkout, base: string, baseCommit: string, also?: ReadonlyArray<string>) => [isClean(of), holdupOf(of, base, baseCommit, also)],
    [
      [checkout({}), 'main', 'b'],
      [checkout({ branch: 'mine' }), 'main', 'b'],
      [checkout({ branch: 'mine' }), 'main', 'b', ['mine']],
      [checkout({ branch: null }), 'main', 'b'],
      [checkout({ branch: null }), 'main', 'a'.repeat(40)],
      [checkout({ uncommitted: ['a'] }), 'main', 'b'],
      [checkout({ midway: 'merge' }), 'main', 'b'],
    ],
  )
  hold(
    'the copies of',
    (worktree: string, number: number | null) => [
      reviewCopyOf(worktree),
      mergeCopyOf(worktree, number),
      evidenceFolderOf(reviewCopyOf(worktree)),
    ],
    [
      ['/w/althar/fix-it/web', 12],
      ['/w/althar/fix it/web', null],
    ],
  )
})
