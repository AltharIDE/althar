import { execFileSync } from 'node:child_process'
import { chmodSync, existsSync, readdirSync, readFileSync, utimesSync, writeFileSync } from 'node:fs'
import { delimiter, join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { type Both, both, same } from './compare'
import { folder } from './folders'
import { busy } from './seeds'
import { AS_IT_BEGAN } from './ways'
import { vary } from './varied'

/*
 * What git said of a task's worktrees, kept between reads of its thread, held to the TypeScript's: the same is kept, and
 * let go of as the same things move, so both say the same after each, what is stale included; and most threads read again
 * start no git.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('/usr/bin/env', ['git', '-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd, encoding: 'utf8' }).trim()

/**
 * Puts a worktree's files a minute in the past and has git note that in its index, so git has nothing of its own left to
 * write there: an edit nobody staged is then one only reading git afresh would see.
 */
const past = (worktree: string) => {
  const ago = new Date(Date.now() - 60_000)
  for (const name of readdirSync(worktree)) if (name !== '.git') utimesSync(join(worktree, name), ago, ago)
  git(worktree, 'update-index', '-q', '--refresh')
}

/** A `git` before the computer's own on the PATH that writes down who started it with what, and what it wrote so far. */
const watched = () => {
  const at = folder('git')
  const log = join(at, 'log')
  const real = execFileSync('/bin/sh', ['-c', 'command -v git'], { encoding: 'utf8' }).trim()
  writeFileSync(log, '')
  writeFileSync(join(at, 'git'), `#!/bin/sh\nprintf '%s %s\\n' "$PPID" "$*" >> '${log}'\nexec '${real}' "$@"\n`)
  chmodSync(join(at, 'git'), 0o755)
  process.env.PATH = `${at}${delimiter}${process.env.PATH}`
  let read = 0
  return () => {
    const all = readFileSync(log, 'utf8').split('\n').slice(0, -1)
    const since = all.slice(read)
    read = all.length
    return since.map((line) => ({ by: Number(line.split(' ', 1)[0]), asked: line.slice(line.indexOf(' ') + 1) }))
  }
}

/** What git says of a thread's task: the rest of it moves as the TypeScript's own work comes to these tasks. */
const SAID = ['files', 'commits', 'here', 'merged', 'changes', 'unshipped', 'nothingBuilt', 'shipRoute'] as const

const ofGit = (answer: unknown) => {
  const { answered } = answer as { answered?: { task: Record<string, unknown> } }
  return answered === undefined ? answer : Object.fromEntries(SAID.map((key) => [key, answered.task[key] ?? null]))
}

const files = (runtimes: Both, threadId: string, fresh = false) =>
  Effect.map(
    same(runtimes, 'GetThread', (client) => client.GetThread({ threadId, limit: 5, fresh }), ofGit),
    ({ answered }) => (answered === undefined ? assert.fail('no thread') : answered.task.files.map((file) => file.path)),
  )

describe('what git said of a thread’s task', () => {
  it.live(
    'is kept as the TypeScript keeps it',
    () =>
      Effect.gen(function* () {
        const store = yield* busy({ items: 0, turns: 0, old: 0 })
        const varied = vary(store)
        const path = process.env.PATH
        const since = watched()
        yield* Effect.addFinalizer(() => Effect.sync(() => (process.env.PATH = path)))
        const runtimes = yield* both(store)
        const made = varied(store.database)
        varied(join(runtimes.profile, 'althar.sqlite'))
        const known = new DatabaseSync(store.database, { readOnly: true })
        const folders = known.prepare(`SELECT path FROM folders WHERE task_id = ? AND access = 'write' AND state = 'ready' ORDER BY rowid`)
        const tasks = [...store.tasks.slice(0, 2), ...made.filter(({ ways }) => !ways.some((way) => AS_IT_BEGAN.includes(way)))]
        let seen = 0
        const again = { reads: 0, quiet: 0 }
        for (const { taskId, threadId } of tasks) {
          const [worktree] = (folders.all(taskId) as Array<{ path: string }>).map((folder) => folder.path)
          if (worktree === undefined || !existsSync(worktree)) continue
          past(worktree)
          yield* files(runtimes, threadId)
          since()
          // Read again with nothing moved.
          const were = yield* files(runtimes, threadId)
          again.reads += 1
          if (!since().some(({ by }) => by === runtimes.runtime.pid)) again.quiet += 1
          // Edited, and nothing staged: git isn't asked, but as the person looks, which is then what is kept.
          writeFileSync(join(worktree, 'by-hand.ts'), 'export {}\n')
          assert.deepStrictEqual(yield* files(runtimes, threadId), were)
          const looked = yield* files(runtimes, threadId, true)
          // Not one that started at no commit known here.
          const read = looked.some((file) => file.endsWith('by-hand.ts'))
          if (read) seen += 1
          assert.deepStrictEqual(yield* files(runtimes, threadId), looked)
          writeFileSync(join(worktree, 'staged.ts'), 'export {}\n')
          assert.deepStrictEqual(yield* files(runtimes, threadId), looked)
          git(worktree, 'add', 'staged.ts')
          const staged = yield* files(runtimes, threadId)
          assert.strictEqual(
            staged.some((file) => file.endsWith('staged.ts')),
            read,
          )
          git(worktree, 'commit', '-qam', 'Both')
          yield* files(runtimes, threadId)
        }
        known.close()
        assert.isAtLeast(seen, 40)
        // Most ask git nothing at all: the rest ask what is a remote's to say, as the TypeScript does.
        assert.isAbove(again.quiet * 2, again.reads)
      }).pipe(Effect.scoped),
    600_000,
  )
})
