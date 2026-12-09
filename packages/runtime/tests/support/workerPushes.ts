import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { realPath } from '@althar/testing'
import { Effect } from 'effect'

import { WORK_REF, type WorkerExecutionPlatform, WorkerPushFailed } from '../../src/store/plans/workerExecution'
import { repository } from './support'

/*
 * A task's checkout on its worker, as the worker has it, and its push from there (workspace/workers/workerPush.ts): the
 * worker's checkout is the task's own copy of its work, and the worker pushes its branch to the code host itself, to a ref of
 * Althar's own there that no pull request follows (`WORK_REF`), as the script it runs in the task's folder there does
 * (`pushScript`, which api/workerHome's tests run itself). The branch itself goes up from the home's copy.
 */

/** What a push from a task's folder on its worker gives the home, as the worker platform says it (`pushFrom`). */
export type WorkerPush = ReturnType<NonNullable<WorkerExecutionPlatform['pushFrom']>>

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Worker', '-c', 'user.email=worker@althar.test', ...args], { cwd, stdio: 'pipe' })
    .toString()
    .trim()

/**
 * A repository whose branches go to a remote of its own on disk (`origin`), at no host Althar is connected to: where a
 * worker pushes a task's branch, at its address as the person's git reaches it.
 */
export const withOrigin = () => {
  const working = repository()
  const origin = realPath(mkdtempSync(join(tmpdir(), 'althar-origin-')))
  git(tmpdir(), 'clone', '-q', '--bare', '--', working, origin)
  git(working, 'remote', 'add', 'origin', origin)
  return { working, origin }
}

/**
 * The task's checkout on its worker, made from the home's copy of it as a start sends it: its commit and history on the
 * task's branch, and none of the home's refs.
 */
export const checkoutThere = (worktree: string) => {
  const there = realPath(mkdtempSync(join(tmpdir(), 'althar-worker-checkout-')))
  git(there, 'init', '-q')
  git(there, 'fetch', '-q', worktree, 'HEAD')
  const branch = git(worktree, 'branch', '--show-current')
  git(there, 'checkout', '-q', ...(branch === '' ? ['--detach'] : ['-b', branch]), 'FETCH_HEAD')
  return there
}

/** A commit of the lead's in the checkout there: a file it wrote, committed. */
export const commitThere = (checkout: string, file: string, text: string, message: string) => {
  execFileSync('sh', ['-c', `printf '%s' "$1" > "$2"`, 'sh', text, file], { cwd: checkout })
  git(checkout, 'add', '-A')
  git(checkout, 'commit', '-q', '-m', message)
  return git(checkout, 'rev-parse', 'HEAD')
}

/**
 * The worker's push from its checkout, as its script there does it: its HEAD to Althar's own ref for `branch` at `url`
 * (`WORK_REF`), forced, as nobody else writes there, and never asking for a password. What it pushed, and whether anything
 * there isn't committed; else why not, in what git said there.
 */
export const pushedFrom = (checkout: string, input: { readonly url: string; readonly branch: string }): WorkerPush =>
  Effect.suspend(() => {
    try {
      execFileSync('git', ['push', '--porcelain', '--no-verify', input.url, `+HEAD:${WORK_REF}${input.branch}`], {
        cwd: checkout,
        stdio: 'pipe',
        env: { ...process.env, GIT_TERMINAL_PROMPT: '0' },
      })
      return Effect.succeed({ commit: git(checkout, 'rev-parse', 'HEAD'), dirty: git(checkout, 'status', '--porcelain') !== '' })
    } catch (error) {
      const { stdout, stderr } = error as { readonly stdout?: Buffer; readonly stderr?: Buffer }
      const said = `${stdout?.toString() ?? ''}${stderr?.toString() ?? ''}`.trim()
      return Effect.fail(new WorkerPushFailed({ why: 'refused', said }))
    }
  })
