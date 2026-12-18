/*
 * What .github/workflows/stress.yml runs: new and changed tests, many times over with no retry. On a pull request,
 * three times each and a changed spec twice: a few minutes, about as long as its other checks, and enough to catch a
 * test that fails one run in three, which is the kind that fails everyone's pull requests and the merge queue. At night
 * (nightly.yml), the tests main changed that day as Chromium runs a new test before it can land, twenty times for a few,
 * fewer for many, and a spec up to five times: what fails one run in ten, found within a day, not one run in ten on
 * main. A slow file runs only as many times as fit in its share of the time, and once the time is spent no package
 * starts: a pull request that changes most tests, as a rename does, stresses what fits and says what it left.
 *
 * `bun stress.ts changed <base>` prints the paths changed since `base`; `bun stress.ts plan <changed> [nightly]` writes
 * the plan for the file of changed paths to GITHUB_OUTPUT; `bun stress.ts run` runs the part of it in PLAN.
 */
import { spawnSync } from 'node:child_process'
import { appendFileSync, readFileSync } from 'node:fs'

/** A package's changed test files, from its own folder. */
export interface Part {
  readonly dir: string
  readonly files: ReadonlyArray<string>
}

export interface Plan {
  /** Every changed test, on Linux, how many times each runs, and the seconds all of them have, shared out. */
  readonly linux: { readonly parts: ReadonlyArray<Part>; readonly runs: number; readonly seconds: number }
  /** Those of packages that also run on Windows (desktop.yml), where tests run three or four times slower: fewer runs, in the same time. */
  readonly windows: Plan['linux']
  /** The changed end-to-end specs, from apps/desktop, how many times each runs, and on how many machines. */
  readonly specs: { readonly files: ReadonlyArray<string>; readonly runs: number; readonly shards: ReadonlyArray<string> }
}

/** The packages desktop.yml tests on Windows. */
const ON_WINDOWS = new Set([
  'apps/cli',
  'apps/desktop',
  'packages/connectors',
  'packages/contracts',
  'packages/transport-node',
  'packages/documents',
  'packages/domain',
  'packages/persistence-sqlite',
  'packages/provider-adapters',
  'packages/runtime',
  'packages/ui',
])

const TEST = /^((?:packages|apps)\/[^/]+)\/((?:tests|src)\/.+\.test\.tsx?)$/
/* Tests that drive real agents or real accounts, which CI doesn't have. */
const REAL = /\/tests\/(agents|real)\//
const SPEC = /^apps\/desktop\/(e2e\/(?!real)[^/]+\.spec\.ts)$/

/** How many times each of `count` files runs: `budget` runs in all, shared out, but never fewer than `least` or more than `most`. */
const share = (count: number, budget: number, least: number, most: number) =>
  count === 0 ? 0 : Math.max(least, Math.min(most, Math.floor(budget / count)))

const byPackage = (files: ReadonlyArray<readonly [string, string]>): ReadonlyArray<Part> => {
  const parts = new Map<string, Array<string>>()
  for (const [dir, file] of files) parts.set(dir, [...(parts.get(dir) ?? []), file])
  return [...parts].map(([dir, files]) => ({ dir, files }))
}

/**
 * What a move leaves unchanged in a file: its words, in any order and any case, with the paths it names relative to
 * itself (`'./x'`, `'../y/z'`) left out and every other file path cut to the file's name. A move rewrites those paths,
 * re-sorts and re-wraps the imports by them, and names a moved file by its new folder and case in comments; a change to
 * what a test does changes its words.
 */
export const withoutRelativePaths = (text: string): string =>
  text
    .replaceAll(/(['"`])\.\.?\/[^'"`\n]*\1/g, '$1$1')
    .replaceAll(/[\w.@-]+(?:\/[\w.@-]+)*\/([\w.-]+\.(?:tsx?|jsx?|json|ya?ml|md|css|rs))\b/g, '$1')
    .toLowerCase()
    .split(/[\s{},;()[\]]+/)
    .filter((word) => word !== '')
    .sort()
    .join(' ')

/**
 * What changed since `base`, as the stress run counts it: what was added, and what was changed or moved besides the
 * relative paths it names. A file moved into a folder, or one whose imports alone follow files that moved, is the same
 * test it was; counted as changed, a pull request that moves many would run each of them over and over and never
 * finish.
 */
export const changedSince = (
  base: string,
  git = (args: ReadonlyArray<string>) => spawnSync('git', args, { encoding: 'utf8' }).stdout,
): string[] => {
  const lines = git(['diff', '-M', '--name-status', '--diff-filter=AMR', base, 'HEAD'])
    .split('\n')
    .filter((line) => line.trim() !== '')
  return lines.flatMap((line) => {
    const [status = '', from = '', moved] = line.split('\t')
    const to = moved ?? from
    if (status.startsWith('A')) return [to]
    const before = withoutRelativePaths(git(['show', `${base}:${from}`]))
    const after = withoutRelativePaths(git(['show', `HEAD:${to}`]))
    return before === after ? [] : [to]
  })
}

/** A pull request's stress run, or the night's (nightly.yml) of what main changed that day. */
export type When = 'pull request' | 'nightly'

export const plan = (changed: ReadonlyArray<string>, when: When = 'pull request'): Plan => {
  const nightly = when === 'nightly'
  const tests = changed.flatMap((path) => {
    const [, dir, file] = TEST.exec(path) ?? []
    return dir !== undefined && file !== undefined && !REAL.test(path) ? [[dir, file] as const] : []
  })
  const windows = tests.filter(([dir]) => ON_WINDOWS.has(dir))
  const specs = changed.flatMap((path) => SPEC.exec(path)?.slice(1, 2) ?? [])
  const specRuns = nightly ? share(specs.length, 20, 2, 5) : share(specs.length, 2, 2, 2)
  // About ten spec runs a machine, each building the app first: four machines at most.
  const shards = Math.min(4, Math.ceil((specs.length * specRuns) / 10))
  return {
    linux: nightly
      ? { parts: byPackage(tests), runs: share(tests.length, 200, 3, 20), seconds: 40 * 60 }
      : { parts: byPackage(tests), runs: share(tests.length, 3, 3, 3), seconds: 15 * 60 },
    // Forty minutes of the hour the night's Windows job has (nightly.yml), as Linux's.
    windows: { parts: byPackage(windows), runs: share(windows.length, 100, 2, 10), seconds: 40 * 60 },
    specs: { files: specs, runs: specRuns, shards: Array.from({ length: shards }, (_, index) => `${index + 1}/${shards}`) },
  }
}

/**
 * How many more runs a package's tests get after a first that took `seconds`: what fits in its share of the budget,
 * no more than planned, and none where the first took all of it. The first run's time includes starting Vitest, so
 * the estimate errs short.
 */
export const moreRuns = (planned: number, seconds: number, share: number): number =>
  Math.max(0, Math.min(planned - 1, Math.floor(share / Math.max(seconds, 1)) - 1))

/**
 * How long past its budget a run may go before what is running stops: a package's runs can't be cut short as they
 * go, so one started late may run over, but never into the job's own limit (stress.yml: thirty minutes on a pull
 * request, an hour at night, each with a few minutes of setup).
 */
const GRACE_SECONDS = 10 * 60

/** Runs Bun with these arguments in a package's folder for at most `seconds`, and gives its exit status, or `late` where it was stopped. */
type RunsBun = (args: ReadonlyArray<string>, cwd: string, seconds: number) => number | null | 'late'

/**
 * Runs each package's changed tests once, timed, and then again as many times as planned or as fit in its share of
 * what is left of the plan's seconds, in an order shuffled by the run's number, with no retry: one failure in any run
 * fails it. Every package runs even when one before it fails, so a run says all that broke, and the seed it prints
 * runs the same order again (`--sequence.seed`). Once the seconds are spent no package starts, and one still running
 * GRACE_SECONDS later is stopped: each is said as left, not failed, since the unit tests ran it once. Whether every
 * run passed.
 */
const run = ({ parts, runs, seconds }: Plan['linux'], seed: string, bun: RunsBun, now: () => number): boolean => {
  // A plan without its runs or its seconds would run each test NaN times, which is once more and checks nothing.
  if (!Number.isFinite(runs) || !Number.isFinite(seconds)) {
    process.stdout.write(`::error::The stress plan needs its runs and seconds, as numbers: ${JSON.stringify({ runs, seconds })}.\n`)
    return false
  }
  const began = now()
  const spent = () => now() - began
  process.stdout.write(`Each test runs up to ${runs} times, shuffled with seed ${seed}.\n`)
  const vitest = (dir: string, files: ReadonlyArray<string>, repeats: number) =>
    bun(
      ['run', 'test', `--repeats=${repeats}`, '--retry=0', '--sequence.shuffle', `--sequence.seed=${seed}`, '--passWithNoTests', ...files],
      dir,
      Math.max(1, seconds + GRACE_SECONDS - spent()),
    )
  const failed: Array<string> = []
  const fewer: Array<string> = []
  const left: Array<string> = []
  parts.forEach(({ dir, files }, at) => {
    if (spent() >= seconds) {
      left.push(dir)
      return
    }
    process.stdout.write(`::group::${dir}: ${files.join(' ')}\n`)
    // What is left of the time, shared among the packages still to run: what one before didn't use goes to those after.
    const share = (seconds - spent()) / (parts.length - at)
    const started = now()
    let status = vitest(dir, files, 0)
    if (status === 0) {
      const more = moreRuns(runs, now() - started, share)
      process.stdout.write(`${dir}: ${more + 1} runs in all.\n`)
      if (more + 1 < Math.min(runs, 3)) fewer.push(`${dir} (${more + 1})`)
      // `--repeats` counts the runs after the first: none more is none of them.
      if (more > 0) status = vitest(dir, files, more - 1)
    }
    process.stdout.write('::endgroup::\n')
    if (status === 'late') left.push(dir)
    else if (status !== 0) failed.push(dir)
  })
  if (fewer.length > 0 || left.length > 0)
    process.stdout.write(
      `::warning::The stress run's ${seconds / 60} minutes went before every changed test had its runs.${
        fewer.length > 0 ? ` Fewer runs: ${fewer.join(', ')}.` : ''
      }${left.length > 0 ? ` Not run here: ${left.join(', ')}; their tests ran once in the unit tests.` : ''}\n`,
    )
  if (failed.length > 0)
    process.stdout.write(
      `::error::A changed test failed in one of its runs, in ${failed.join(', ')}. It fails sometimes: find why before it lands.\n`,
    )
  return failed.length === 0
}

/** Writes the plan for the changed paths in the file `list`, a path a line, to the file `output` (GITHUB_OUTPUT), and to the log. */
const writePlan = (list: string, when: When, output: string) => {
  const planned = plan(
    readFileSync(list, 'utf8')
      .split('\n')
      .filter((line) => line.trim() !== ''),
    when,
  )
  appendFileSync(
    output,
    [
      `linux=${JSON.stringify(planned.linux)}`,
      `windows=${JSON.stringify(planned.windows)}`,
      `specs=${JSON.stringify(planned.specs)}`,
      `any-linux=${planned.linux.parts.length > 0}`,
      `any-windows=${planned.windows.parts.length > 0}`,
      `any-specs=${planned.specs.files.length > 0}`,
      '',
    ].join('\n'),
  )
  process.stdout.write(`${JSON.stringify(planned, undefined, 2)}\n`)
}

/**
 * What `bun stress.ts` does with its arguments, in the environment its step gives it, as the file's comment says:
 * `changed <base>` prints what changed since `base` (`changedSince`, with `git`), `plan <changed> [nightly]` writes
 * the plan where GITHUB_OUTPUT says, and `run` runs the part of it in PLAN, shuffled by the run's number. Whether it
 * passed; anything else runs nothing.
 */
export const command = (
  [mode, list, when]: ReadonlyArray<string>,
  env = process.env,
  git?: (args: ReadonlyArray<string>) => string,
  bun: RunsBun = (args, cwd, seconds) => {
    const ran = spawnSync('bun', args, { cwd, stdio: 'inherit', timeout: Math.ceil(seconds * 1000) })
    return (ran.error as NodeJS.ErrnoException | undefined)?.code === 'ETIMEDOUT' ? 'late' : ran.status
  },
  now = () => performance.now() / 1000,
): boolean => {
  if (mode === 'changed' && list !== undefined)
    process.stdout.write(
      changedSince(list, git)
        .map((path) => `${path}\n`)
        .join(''),
    )
  if (mode === 'plan' && list !== undefined && env.GITHUB_OUTPUT !== undefined)
    writePlan(list, when === 'nightly' ? 'nightly' : 'pull request', env.GITHUB_OUTPUT)
  if (mode === 'run' && env.PLAN !== undefined) return run(JSON.parse(env.PLAN) as Plan['linux'], env.GITHUB_RUN_ID ?? '1', bun, now)
  return true
}

/* Run by its path, not imported: a test's process may have arguments, and a PLAN, of its own. */
if ((process.argv[1] ?? '').replaceAll('\\', '/').endsWith('/stress.ts') && !command(process.argv.slice(2))) process.exit(1)
