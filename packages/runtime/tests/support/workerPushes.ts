import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { realPath } from '@althar/testing'
import { Effect } from 'effect'

import { type WorkerExecutionPlatform, WorkerPushFailed } from '../../src/store/plans/workerExecution'
import { repository } from './support'

/*
 * A task's checkout on its worker, as the worker has it, and its send from there (workspace/workers/workerPush.ts): the
 * worker's checkout is the task's own copy of its work, and the worker sends its commits the workspace doesn't have as a git
 * bundle over its own connection, as the script it runs in the task's folder there does (`sendScript`, which
 * api/workerWorkspace's tests run itself). Nothing goes to the code host: the branch goes up from the workspace's copy.
 */

/** What a push from a task's folder on its worker gives the workspace, as the worker platform says it (`pushFrom`). */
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
 * The task's checkout on its worker, made from the workspace's copy of it as a start sends it: its commit and history on the
 * task's branch, and none of the workspace's refs.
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
  // Written as it is, not through a shell, which on Windows takes a trailing newline off what it's given.
  writeFileSync(join(checkout, file), text)
  git(checkout, 'add', '-A')
  git(checkout, 'commit', '-q', '-m', message)
  return git(checkout, 'rev-parse', 'HEAD')
}

/**
 * The worker's send from its checkout, as its script there does it: its HEAD, with its commits the workspace doesn't have
 * (`known`) as a git bundle in a file here, or none where the workspace has the head already. What it sent, and whether anything
 * there isn't committed; else why not, in what git said there.
 */
export const pushedFrom = (checkout: string, input: { readonly known: ReadonlyArray<string> }): WorkerPush =>
  Effect.suspend((): WorkerPush => {
    try {
      const commit = git(checkout, 'rev-parse', 'HEAD')
      const dirty = git(checkout, 'status', '--porcelain') !== ''
      const has = (one: string) => {
        try {
          git(checkout, 'cat-file', '-e', `${one}^{commit}`)
          return true
        } catch {
          return false
        }
      }
      const shared = input.known.filter(has)
      const isAncestor = (one: string) => {
        try {
          git(checkout, 'merge-base', '--is-ancestor', commit, one)
          return true
        } catch {
          return false
        }
      }
      if (shared.some(isAncestor)) return Effect.succeed({ commit, dirty, bundle: null })
      const bundle = join(realPath(mkdtempSync(join(tmpdir(), 'althar-sent-'))), 'work.bundle')
      git(checkout, 'bundle', 'create', bundle, 'HEAD', ...shared.map((one) => `^${one}`))
      return Effect.succeed({ commit, dirty, bundle })
    } catch (error) {
      const { stdout, stderr } = error as { readonly stdout?: Buffer; readonly stderr?: Buffer }
      const said = `${stdout?.toString() ?? ''}${stderr?.toString() ?? ''}`.trim()
      return Effect.fail(new WorkerPushFailed({ why: 'refused', said }))
    }
  })
