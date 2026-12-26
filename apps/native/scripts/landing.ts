/*
 * The two pull requests the native app comes to main in (docs/plans/native/switch.md, step 1), made as branches here from a
 * branch that holds main:
 *
 *   node apps/native/scripts/landing.ts [<branch>, HEAD without one]
 *
 * `land/shared` is one commit on main: all of it but the native app. `land/native` is one commit on that: the app, what
 * builds it, and the tests that open its files. Its tree is the branch's own, to the byte. Run again whenever the branch or
 * main moves: both are made anew. Nothing is pushed, and what is checked out stays as it is.
 *
 * In this order because the app is tried by the shared half: native.yml drives it through apps/desktop/e2e/driver, on a
 * runtime that speaks to it. And GitHub starts a workflow by the first 3,000 files of a pull request alone: the shared half
 * is under them, so every check it reaches runs.
 */
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, posix } from 'node:path'

const MAIN = 'origin/main'
const SHARED = 'land/shared'
const NATIVE = 'land/native'
const MOST_FILES = 3_000

/** The native app itself, what only it runs, and the release, which reads from its folder which app goes out. */
const OWN = [
  /^apps\/native\//,
  /^\.github\/workflows\/(?:native[^/]*|release)\.yml$/,
  /^\.github\/actions\/native\//,
  // What only its workflows run.
  /^\.github\/scripts\/(?:(?:test_)?ran\.py|larger-display\.swift)$/,
]
/** A module that opens the native app's own by an import. */
const OPENS = /(?:from|import\()\s*'(?:\.\.\/)+native\/[^']+'/

const git = (args: ReadonlyArray<string>, options: { readonly input?: string; readonly index?: string } = {}) =>
  execFileSync('git', args, {
    encoding: 'utf8',
    maxBuffer: 1 << 28,
    ...(options.input === undefined ? {} : { input: options.input }),
    env: { ...process.env, ...(options.index === undefined ? {} : { GIT_INDEX_FILE: options.index }) },
  })

/** The lockfile with no native app in it, as an install without its folder has it. */
export const withoutNative = (lock: string): string => {
  const without = lock
    .replace(/^ {4}"apps\/native": \{\n[\s\S]*?^ {4}\},\n/m, '')
    .replace(/^ {4}"@althar\/native": \["@althar\/native@workspace:apps\/native"\],\n\n?/m, '')
  if (without.includes('apps/native')) throw new Error('bun.lock names apps/native in a way this doesn’t know')
  return without
}

/** What a module imports by where it is, without its ending. */
const imported = (path: string, text: string) =>
  [...text.matchAll(/(?:from|import\()\s*'(\.{1,2}\/[^']+)'/g)].map(([, to]) => posix.join(posix.dirname(path), to!).replace(/\.tsx?$/, ''))

/** Which of what changed wait for the native app: its own, what opens its files, and what imports one that waits. */
export const waiting = (changed: ReadonlyMap<string, string>): ReadonlySet<string> => {
  const modules = [...changed].filter(([path]) => /\.tsx?$/.test(path))
  const wait = new Set([...changed.keys()].filter((path) => OWN.some((own) => own.test(path))))
  for (const [path, text] of modules) if (OPENS.test(text)) wait.add(path)
  for (let before = -1; before !== wait.size;) {
    before = wait.size
    const names = new Set([...wait].map((path) => path.replace(/\.tsx?$/, '')))
    for (const [path, text] of modules) if (imported(path, text).some((to) => names.has(to))) wait.add(path)
  }
  return wait
}

const make = (from: string) => {
  const head = git(['rev-parse', '--verify', `${from}^{commit}`]).trim()
  const main = git(['rev-parse', '--verify', MAIN]).trim()
  if (git(['merge-base', head, main]).trim() !== main) throw new Error(`${from} doesn’t hold ${MAIN}: merge it first`)
  const changed = git(['diff', '--no-renames', '--name-status', '-z', main, head]).split('\0').slice(0, -1)
  const paths = changed.flatMap((one, i) => (i % 2 === 0 ? [{ how: one, path: changed[i + 1]! }] : []))
  const read = (how: string, path: string) => (how === 'D' || !/\.tsx?$/.test(path) ? '' : git(['show', `${head}:${path}`]))
  const wait = waiting(new Map(paths.map(({ how, path }) => [path, read(how, path)])))
  const later = paths.filter(({ path }) => wait.has(path))

  const folder = mkdtempSync(join(tmpdir(), 'althar-landing-'))
  try {
    const index = join(folder, 'index')
    git(['read-tree', head], { index })
    // As main has each that waits, or not at all.
    const none = '0'.repeat(40)
    const back = later.map(({ path }) => {
      const [was] = git(['ls-tree', main, '--', path]).split('\t')
      const [mode, , id] = was === undefined || was === '' ? ['0', '', none] : was.split(' ')
      return `${mode} ${id}\t${path}\0`
    })
    const lock = git(['hash-object', '-w', '--stdin'], { input: withoutNative(git(['show', `${head}:bun.lock`])) }).trim()
    git(['update-index', '-z', '--index-info'], { index, input: `${back.join('')}100644 ${lock}\tbun.lock\0` })
    const commit = (tree: string, parent: string, words: string) => git(['commit-tree', tree, '-p', parent, '-m', words]).trim()
    const shared = commit(git(['write-tree'], { index }).trim(), main, 'What the native app shares with the Electron app')
    const native = commit(git(['rev-parse', `${head}^{tree}`]).trim(), shared, 'Althar’s native app')
    git(['branch', '--force', '--no-track', SHARED, shared])
    git(['branch', '--force', '--no-track', NATIVE, native])
    const files = (a: string, b: string) => git(['diff', '--no-renames', '--name-only', a, b]).split('\n').length - 1
    const first = files(main, shared)
    process.stdout.write(`${SHARED} ${shared.slice(0, 9)}: ${first} files on ${MAIN} ${main.slice(0, 9)}\n`)
    process.stdout.write(`${NATIVE} ${native.slice(0, 9)}: ${files(shared, native)} files on ${SHARED}, as ${from} ${head.slice(0, 9)}\n`)
    const tests = later.filter(({ path }) => !OWN.some((own) => own.test(path)))
    process.stdout.write(
      `Waiting for the app, as they open its files or import one that does:\n${tests.map(({ path }) => `  ${path}\n`).join('')}`,
    )
    if (first > MOST_FILES) throw new Error(`${SHARED} is past the ${MOST_FILES} files GitHub looks at to start a workflow`)
  } finally {
    rmSync(folder, { recursive: true, force: true })
  }
}

if (import.meta.main) make(process.argv[2] ?? 'HEAD')
