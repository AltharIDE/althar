import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { removeTreeSync } from '@althar/testing'
import { describe, it } from 'vitest'

import { stress, summary } from './load'

/*
 * How long what a card asks git takes on a large repository, run by hand (vite.real.config.ts), never in CI:
 *
 *   cd packages/runtime
 *   ALTHAR_RUN=git bunx vp test run --config vite.real.config.ts tests/real/gitStatus.test.ts
 *
 * For a repository of each size (`ALTHAR_GIT_FILES`, 10,000, 100,000 and 300,000 files, a thousand to a folder, each a
 * few lines), committed, then changed as a task changes one: five files edited and two added. Then, warm, each command
 * a card's look at its worktree runs (read/queries/worktrees.ts, workspace/worktrees/diffs.ts), and the two statuses
 * the runtime runs (kit/git/git.ts `trackedStatus`, workspace/elsewhere/look.ts): each `ALTHAR_GIT_REPEATS` times,
 * idle, and with every core and the disk busy as the responsiveness run's load makes them. Each reads every file's
 * entry in the index against the disk, so each grows with the repository, not with the change.
 */

const file = join(import.meta.dirname, '../../test-results/responsiveness-run.json')
const kept: Readonly<Record<string, string>> = existsSync(file) ? (JSON.parse(readFileSync(file, 'utf8')) as Record<string, string>) : {}
const setting = (name: string, otherwise: string) => process.env[name] ?? kept[name] ?? otherwise
const runs = setting('ALTHAR_RUN', 'responsiveness') === 'git'
const SIZES = setting('ALTHAR_GIT_FILES', '10000,100000,300000').split(',').map(Number)
const REPEATS = Number(setting('ALTHAR_GIT_REPEATS', '7'))
const OUT = setting('ALTHAR_GIT_OUT', join(import.meta.dirname, '../../test-results/git-status.json'))

const git = (cwd: string, ...args: ReadonlyArray<string>) =>
  execFileSync('git', [...args], { cwd, maxBuffer: 1024 ** 3, stdio: ['ignore', 'pipe', 'ignore'] }).toString()

/** A repository of `files` files, committed, with a task's change on it: its folder and the commit it started from. */
const repository = (files: number) => {
  const folder = mkdtempSync(join(tmpdir(), `althar-git-${files}-`))
  git(folder, 'init', '-q', '-b', 'main')
  git(folder, 'config', 'user.email', 'fake@althar.test')
  git(folder, 'config', 'user.name', 'Fake')
  // No collection in the background, which would still be writing as the folder is removed, nor during a timing.
  git(folder, 'config', 'gc.auto', '0')
  for (let index = 0; index < files; index += 1) {
    const path = join(folder, 'src', `part${Math.floor(index / 1000)}`, `file${index}.ts`)
    if (index % 1000 === 0) mkdirSync(dirname(path), { recursive: true })
    writeFileSync(path, `export const value${index} = ${index}\n// The checkout retries once when the payment call fails.\n`)
  }
  git(folder, 'add', '-A')
  git(folder, 'commit', '-q', '-m', 'Start')
  const base = git(folder, 'rev-parse', 'HEAD').trim()
  git(folder, 'checkout', '-q', '-b', 'retry')
  for (let index = 0; index < 5; index += 1) {
    const path = join(folder, 'src', `part${index}`, `file${index * 1000}.ts`)
    writeFileSync(path, `${readFileSync(path, 'utf8')}export const retried${index} = true\n`)
  }
  for (let index = 0; index < 2; index += 1) writeFileSync(join(folder, 'src', `added${index}.ts`), `export const added = ${index}\n`)
  return { folder, base }
}

/** What a card's look at a worktree asks git, and the runtime's two statuses. */
const COMMANDS = (base: string): ReadonlyArray<readonly [string, ReadonlyArray<string>]> => [
  ['diff --raw --numstat <base> (a card’s files)', ['diff', '--raw', '--numstat', '-z', '-M', base]],
  ['diff --name-only HEAD (a card’s uncommitted)', ['diff', '--name-only', '-z', 'HEAD']],
  ['ls-files --others (a card’s new files)', ['--literal-pathspecs', 'ls-files', '--others', '--exclude-standard', '-z']],
  ['status, tracked only (trackedStatus)', ['status', '--porcelain', '--untracked-files=no', '--ignore-submodules=all']],
  ['status, untracked too (look.ts)', ['status', '--porcelain=v1', '-z', '--untracked-files=normal']],
]

/** Each command, run `REPEATS` times one after another, after one run to warm the cache: their times in ms. */
const timeAll = (folder: string, base: string) =>
  Object.fromEntries(
    COMMANDS(base).map(([name, args]) => {
      git(folder, ...args)
      const times: Array<number> = []
      for (let index = 0; index < REPEATS; index += 1) {
        const began = performance.now()
        git(folder, ...args)
        times.push(performance.now() - began)
      }
      return [name, summary(times)]
    }),
  )

describe.runIf(runs)('git on a large repository', () => {
  it('times what a card asks git, by the repository’s size', async () => {
    const results: Array<Record<string, unknown>> = []
    for (const files of SIZES) {
      const began = performance.now()
      const { folder, base } = repository(files)
      const made = Math.round((performance.now() - began) / 1000)
      try {
        const idle = timeAll(folder, base)
        const load = stress('normal')
        // Its processes take a moment to take the cores.
        await new Promise((resolve) => setTimeout(resolve, 2000))
        let busy: ReturnType<typeof timeAll>
        try {
          busy = timeAll(folder, base)
        } finally {
          load.stop()
        }
        const one = { files, madeIn: made, idle, busy }
        results.push(one)
        process.stdout.write(`${JSON.stringify(one, null, 1)}\n`)
      } finally {
        removeTreeSync(folder)
      }
    }
    const lines = results.flatMap((one) =>
      Object.keys(one.idle as object).map((name) => {
        const idle = (one.idle as Record<string, { p50: number; max: number }>)[name]
        const busy = (one.busy as Record<string, { p50: number; max: number }>)[name]
        return `${String(one.files).padStart(7)}  ${name.padEnd(48)}  idle p50 ${String(idle?.p50).padStart(5)} max ${String(idle?.max).padStart(5)}  busy p50 ${String(busy?.p50).padStart(5)} max ${String(busy?.max).padStart(5)}`
      }),
    )
    process.stdout.write(`\n${lines.join('\n')}\n`)
    mkdirSync(dirname(OUT), { recursive: true })
    writeFileSync(OUT, JSON.stringify({ git: git(tmpdir(), '--version').trim(), repeats: REPEATS, results }, null, 2))
  })
})
