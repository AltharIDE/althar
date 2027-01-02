/*
 * The three pull requests the native app and the runtime in Rust come to main in (docs/plans/native/switch.md, step 1), made
 * as branches here from a branch that holds main:
 *
 *   node apps/native/scripts/landing.ts [<branch>, HEAD without one]
 *
 * `land/shared` is one commit on main: all of it but the native app and the runtime. `land/native` is one commit on that: the
 * app, what builds it, and the tests that open its files. `land/runtime` is one commit on that: the runtime, its harness and
 * workflow, and what can't pass without them. Its tree is the branch's own, to the byte. Run again whenever the branch or
 * main moves: all are made anew. Nothing is pushed, and what is checked out stays as it is.
 *
 * In this order because the app is tried by the shared half: native.yml drives it through apps/desktop/e2e/driver, on a
 * runtime that speaks to it. The runtime in Rust is what neither needs, so it comes last.
 *
 * GitHub starts a workflow by the first 3,000 files of a pull request alone. The shared half must be under them, so every
 * check it reaches runs. `land/native` may be past them: GitHub lists files by path, so what is past them is the last of the
 * app's own and of what follows it, and the app's workflows have started by then.
 *
 * The two earlier branches stand without what comes after: the root Cargo.toml has no member that isn't there, Cargo.lock
 * is what cargo writes for that offline, bun.lock names no package that isn't there, and no script runs a file that waits.
 */
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, posix } from 'node:path'

const MAIN = 'origin/main'
const SHARED = 'land/shared'
const NATIVE = 'land/native'
const RUNTIME = 'land/runtime'
const MOST_FILES = 3_000

/** What one pull request holds: files of its own, and the modules that open them. */
interface Part {
  readonly own: ReadonlyArray<RegExp>
  readonly opens: (text: string) => boolean
}

/** A module that opens the native app's own by an import. */
const OPENS = /(?:from|import\()\s*'(?:\.\.\/)+native\/[^']+'/
/** A path into the runtime in Rust, as code has one: a pattern of several (`*`) opens none. */
const PATH = /(['"`])[^'"`\n*]*apps\/runtime\/[^'"`\n*]*\1/

/** The native app itself, what only it runs, and the release, which reads from its folder which app goes out. */
export const APP: Part = {
  own: [
    /^apps\/native\//,
    /^\.github\/workflows\/(?:native[^/]*|release)\.yml$/,
    /^\.github\/actions\/native\//,
    // What only its workflows run.
    /^\.github\/scripts\/(?:(?:test_)?ran\.py|larger-display\.swift)$/,
  ],
  opens: (text) => OPENS.test(text),
}

/** The runtime in Rust, the harness that holds it to the TypeScript's, and the tests, scripts and configs that open it. */
export const RUST: Part = {
  own: [
    /^apps\/runtime\//,
    /^packages\/runtime-conformance\//,
    /^\.github\/workflows\/runtime\.yml$/,
    // They build one of its crates, which they name by no path.
    /^packages\/persistence-sqlite\/(?:vite\.rust\.config|tests\/database\/rustMade\.test)\.ts$/,
  ],
  // A comment that names it opens nothing.
  opens: (text) => text.split('\n').some((line) => !/^\s*(?:\*|\/\/|\/\*)/.test(line) && PATH.test(line)),
}

const git = (args: ReadonlyArray<string>, options: { readonly input?: string; readonly index?: string } = {}) =>
  execFileSync('git', args, {
    encoding: 'utf8',
    maxBuffer: 1 << 28,
    ...(options.input === undefined ? {} : { input: options.input }),
    env: { ...process.env, ...(options.index === undefined ? {} : { GIT_INDEX_FILE: options.index }) },
  })

/** The lockfile without a workspace package, as an install without its folder has it. */
export const withoutPackage = (lock: string, folder: string, name: string): string => {
  const without = lock
    .replace(new RegExp(`^ {4}"${folder}": \\{\\n[\\s\\S]*?^ {4}\\},\\n`, 'm'), '')
    .replace(new RegExp(`^ {4}"${name}": \\["${name}@workspace:${folder}"\\],\\n\\n?`, 'm'), '')
  if (without.includes(folder)) throw new Error(`bun.lock names ${folder} in a way this doesn’t know`)
  return without
}

/** The root Cargo.toml without the runtime’s crates: cargo refuses a pattern that matches nothing. */
export const withoutCrates = (manifest: string): string => {
  const without = manifest.replace(/, "apps\/runtime\/crates\/\*"|"apps\/runtime\/crates\/\*", /, '')
  if (/^members = .*apps\/runtime/m.test(without)) throw new Error('Cargo.toml names apps/runtime in a way this doesn’t know')
  return without
}

/** A package.json whose scripts run none of `gone`, paths from its folder: a step that did is left out of its script. */
export const withoutScripts = (manifest: string, gone: ReadonlyArray<string>): string => {
  const read = JSON.parse(manifest) as { scripts?: Record<string, string> }
  let changed = false
  for (const [name, script] of Object.entries(read.scripts ?? {})) {
    const steps = script.split(' && ')
    const left = steps.filter((step) => !step.split(' ').some((word) => gone.includes(word)))
    if (left.length === steps.length) continue
    changed = true
    if (left.length === 0) delete read.scripts![name]
    else read.scripts![name] = left.join(' && ')
  }
  return changed ? `${JSON.stringify(read, null, 2)}\n` : manifest
}

/** What a module imports by where it is, without its ending. */
const imported = (path: string, text: string) =>
  [...text.matchAll(/(?:from|import\()\s*'(\.{1,2}\/[^']+)'/g)].map(([, to]) => posix.join(posix.dirname(path), to!).replace(/\.tsx?$/, ''))

/** Which of what changed wait for a part: its own, what opens its files, and what imports one that waits. */
export const waiting = (changed: ReadonlyMap<string, string>, { own, opens }: Part): ReadonlySet<string> => {
  const modules = [...changed].filter(([path]) => /\.[jt]sx?$/.test(path))
  const wait = new Set([...changed.keys()].filter((path) => own.some((one) => one.test(path))))
  for (const [path, text] of modules) if (opens(text)) wait.add(path)
  for (let before = -1; before !== wait.size;) {
    before = wait.size
    const names = new Set([...wait].map((path) => path.replace(/\.tsx?$/, '')))
    for (const [path, text] of modules) if (imported(path, text).some((to) => names.has(to))) wait.add(path)
  }
  return wait
}

/** The Cargo.lock cargo writes, offline, for a tree’s Cargo files: what is in it stays at its version. */
const cargoLock = (index: string, folder: string): string => {
  const files = git(['ls-files', '-z'], { index })
    .split('\0')
    .filter((path) => /(?:^|\/)(?:Cargo\.(?:toml|lock)|rust-toolchain\.toml)$|\.rs$/.test(path) && !path.startsWith('apps/native/'))
  git(['checkout-index', `--prefix=${folder}/`, '-z', '--stdin'], { index, input: files.map((path) => `${path}\0`).join('') })
  const lock = () => readFileSync(join(folder, 'Cargo.lock'), 'utf8')
  const packages = (text: string) =>
    [...text.matchAll(/^name = "([^"]+)"\nversion = "([^"]+)"/gm)].map(([, name, version]) => `${name} ${version}`)
  const had = new Set(packages(lock()))
  execFileSync('cargo', ['update', '--workspace', '--offline'], { cwd: folder, stdio: 'pipe' })
  const moved = packages(lock()).filter((one) => !had.has(one))
  if (moved.length > 0) throw new Error(`cargo moved ${moved.join(', ')} in Cargo.lock`)
  return lock()
}

const make = (from: string) => {
  const head = git(['rev-parse', '--verify', `${from}^{commit}`]).trim()
  const main = git(['rev-parse', '--verify', MAIN]).trim()
  if (git(['merge-base', head, main]).trim() !== main) throw new Error(`${from} doesn’t hold ${MAIN}: merge it first`)
  const changed = git(['diff', '--no-renames', '--name-status', '-z', main, head]).split('\0').slice(0, -1)
  const paths = changed.flatMap((one, i) => (i % 2 === 0 ? [{ how: one, path: changed[i + 1]! }] : []))
  const read = (how: string, path: string) => (how === 'D' || !/\.[jt]sx?$/.test(path) ? '' : git(['show', `${head}:${path}`]))
  const texts = new Map(paths.map(({ how, path }) => [path, read(how, path)]))
  const rust = waiting(texts, RUST)
  const app = waiting(texts, APP)

  const folder = mkdtempSync(join(tmpdir(), 'althar-landing-'))
  try {
    const show = (path: string) => git(['show', `${head}:${path}`])
    /** The branch’s tree with each that waits as main has it, or not at all, and what names one mended. */
    const without = (name: string, wait: ReadonlySet<string>, lock: string): string => {
      const index = join(folder, `${name}.index`)
      git(['read-tree', head], { index })
      const none = '0'.repeat(40)
      const back = [...wait].map((path) => {
        const [was] = git(['ls-tree', main, '--', path]).split('\t')
        const [mode, , id] = was === undefined || was === '' ? ['0', '', none] : was.split(' ')
        return `${mode} ${id}\t${path}\0`
      })
      git(['update-index', '-z', '--index-info'], { index, input: back.join('') })
      const put = (path: string, text: string) => {
        const id = git(['hash-object', '-w', '--stdin'], { input: text }).trim()
        git(['update-index', '--cacheinfo', `100644,${id},${path}`], { index })
      }
      put('bun.lock', lock)
      for (const { how, path } of paths) {
        if (how === 'D' || wait.has(path) || !path.endsWith('/package.json')) continue
        const inside = `${posix.dirname(path)}/`
        const gone = [...rust].filter((one) => one.startsWith(inside)).map((one) => one.slice(inside.length))
        const was = show(path)
        const now = withoutScripts(was, gone)
        if (now !== was) put(path, now)
      }
      put('Cargo.toml', withoutCrates(show('Cargo.toml')))
      put('Cargo.lock', cargoLock(index, join(folder, name)))
      return git(['write-tree'], { index }).trim()
    }
    const lock = withoutPackage(show('bun.lock'), 'packages/runtime-conformance', '@althar/runtime-conformance')
    const commit = (tree: string, parent: string, words: string) => git(['commit-tree', tree, '-p', parent, '-m', words]).trim()
    const shared = commit(
      without('shared', new Set([...app, ...rust]), withoutPackage(lock, 'apps/native', '@althar/native')),
      main,
      'What the native app shares with the Electron app',
    )
    const native = commit(without('native', rust, lock), shared, 'Althar’s native app')
    const runtime = commit(git(['rev-parse', `${head}^{tree}`]).trim(), native, 'Althar’s runtime in Rust')
    git(['branch', '--force', '--no-track', SHARED, shared])
    git(['branch', '--force', '--no-track', NATIVE, native])
    git(['branch', '--force', '--no-track', RUNTIME, runtime])

    const files = (a: string, b: string) => git(['diff', '--no-renames', '--name-only', a, b]).split('\n').length - 1
    const first = files(main, shared)
    const second = files(shared, native)
    process.stdout.write(`${SHARED} ${shared.slice(0, 9)}: ${first} files on ${MAIN} ${main.slice(0, 9)}\n`)
    process.stdout.write(`${NATIVE} ${native.slice(0, 9)}: ${second} files on ${SHARED}\n`)
    process.stdout.write(
      `${RUNTIME} ${runtime.slice(0, 9)}: ${files(native, runtime)} files on ${NATIVE}, as ${from} ${head.slice(0, 9)}\n`,
    )
    const listed = (wait: ReadonlySet<string>, { own }: Part) =>
      [...wait]
        .filter((path) => !own.some((one) => one.test(path)))
        .toSorted()
        .map((path) => `  ${path}\n`)
        .join('')
    process.stdout.write(`Waiting for the app, as they open its files or import one that does:\n${listed(app, APP)}`)
    process.stdout.write(`Waiting for the runtime, likewise:\n${listed(rust, RUST)}`)
    if (second > MOST_FILES) process.stdout.write(`${NATIVE} is past the ${MOST_FILES} files GitHub looks at, as it may be\n`)
    if (first > MOST_FILES) throw new Error(`${SHARED} is past the ${MOST_FILES} files GitHub looks at to start a workflow`)
  } finally {
    rmSync(folder, { recursive: true, force: true })
  }
}

if (import.meta.main) make(process.argv[2] ?? 'HEAD')
