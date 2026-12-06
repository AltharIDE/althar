import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { repository, runtime, task, turns, until } from '../../support/support'

/*
 * A task whose worktree Althar doesn't know the commit of where it started,
 * as one kept before it recorded that: its lead's brief says the branch it
 * started from, with no commit and nothing changed since; its reviewer sees
 * the change against where its branch meets the branch it goes into. And a
 * reviewer of a branch that brought in newer work from that branch sees only
 * the task's own change, from where they meet now (DEV-311).
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })

/** A folder holding a repository for each name. */
const folderOf = (...names: ReadonlyArray<string>) => {
  const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-folder-')))
  for (const name of names) {
    const path = join(folder, name)
    mkdirSync(path)
    git(path, 'init', '-q', '-b', 'main')
    writeFileSync(join(path, 'README.md'), `# ${name}\n`)
    git(path, 'add', '.')
    git(path, 'commit', '-q', '-m', 'Start')
  }
  return folder
}

/** Forgets the commit each of the task's worktrees started from. */
const forget = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [before] = yield* sql<{ baseCommit: string; baseRef: string }>`
      SELECT base_commit, base_ref FROM workspaces WHERE task_id = ${taskId} ORDER BY rowid`
    yield* sql`UPDATE workspaces SET base_commit = NULL WHERE task_id = ${taskId}`
    return before ?? assert.fail('no worktree')
  })

describe('a task whose worktree’s starting commit isn’t known', () => {
  it.live('has its lead briefed with the branch it started from alone', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task: created } = yield* task()
      const { baseCommit, baseRef } = yield* forget(created.taskId)
      yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      const [first] = yield* until(turns(created.threadId), (rows) => rows[0]?.state === 'completed')
      assert.include(first?.prompt, `which started from ${baseRef}.`)
      assert.notInclude(first?.prompt, baseCommit.slice(0, 12))
      assert.notInclude(first?.prompt, 'Changed since the start:')
    }).pipe(Effect.provide(runtime())),
  )

  for (const several of [false, true])
    it.live(`has its reviewer see the change against where it meets its base, in ${several ? 'each repository' : 'its repository'}`, () =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const projects = yield* Projects
        const plans = yield* Plans
        const instance = yield* Instance
        const project = yield* projects.open({
          envelope: yield* Runtime.envelope('project.open', {}),
          path: several ? folderOf('api', 'web') : repository(),
        })
        const created = yield* projects.createTask({
          envelope: yield* Runtime.envelope('task.create', {}),
          projectId: project.projectId,
          title: 'Retry the checkout',
          description: several ? 'Do it. [lead:finish] [review:pass]' : 'Do it. [lead:finish] [lead:edit] [review:pass]',
          draft: true,
          ...(several ? { repositories: ['api', 'web'] } : {}),
        })
        yield* forget(created.taskId)
        // A task with a review builds something first: nothing built runs no review.
        if (several) {
          const worktrees = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${created.taskId}`
          for (const worktree of worktrees) {
            writeFileSync(join(worktree.path, 'retry.txt'), 'retry\n')
            git(worktree.path, 'add', '.')
            git(worktree.path, 'commit', '-q', '-m', 'Retry')
          }
        }
        const planId = yield* plans.propose({
          projectId: project.projectId as ProjectId,
          taskId: created.taskId,
          steps: [
            { key: 'implement', agentId: 'codex', model: null, skipped: false },
            { key: 'review', agentId: 'claude-code', model: null, skipped: false },
          ],
          reason: null,
          actorId: instance.personId,
          end: null,
          held: true,
        })
        yield* plans.start(planId, instance.personId)
        const [briefed] = yield* until(
          sql<{ prompt: string }>`
            SELECT d.prompt FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
            WHERE t.task_id = ${created.taskId} AND t.kind = 'step' ORDER BY d.requested_at LIMIT 1`,
          (rows) => rows.length === 1,
        )
        if (several) assert.match(briefed?.prompt ?? '', /\n- api: .+, `git diff [0-9a-f]{40}`/)
        else assert.match(briefed?.prompt ?? '', /See the change with `git diff [0-9a-f]{40}` there/)
      }).pipe(Effect.provide(runtime())),
    )
})

/** A commit of a file in `cwd`, its sha. */
const commit = (cwd: string, file: string, message: string) => {
  writeFileSync(join(cwd, file), `${message}\n`)
  git(cwd, 'add', '.')
  git(cwd, 'commit', '-q', '-m', message)
  return git(cwd, 'rev-parse', 'HEAD').toString().trim()
}

/** A task's worktree, its repository's checkout, and its first review's brief once `arrange` has shaped them. */
const reviewed = (
  arrange: (at: {
    readonly root: string
    readonly worktree: { readonly id: string; readonly path: string; readonly baseCommit: string; readonly baseRef: string }
  }) => Effect.Effect<void, unknown, SqlClient.SqlClient>,
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const projects = yield* Projects
    const plans = yield* Plans
    const instance = yield* Instance
    const root = repository()
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
    const created = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title: 'Retry the checkout',
      description: 'Do it. [lead:finish] [review:pass]',
      draft: true,
    })
    const [worktree] = yield* sql<{ id: string; path: string; baseCommit: string; baseRef: string }>`
      SELECT id, path, base_commit, base_ref FROM workspaces WHERE task_id = ${created.taskId}`
    if (worktree === undefined) return assert.fail('no worktree')
    yield* arrange({ root, worktree })
    const planId = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: created.taskId,
      steps: [
        { key: 'implement', agentId: 'codex', model: null, skipped: false },
        { key: 'review', agentId: 'claude-code', model: null, skipped: false },
      ],
      reason: null,
      actorId: instance.personId,
      end: null,
      held: true,
    })
    yield* plans.start(planId, instance.personId)
    const [briefed] = yield* until(
      sql<{ prompt: string }>`
        SELECT d.prompt FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
        WHERE t.task_id = ${created.taskId} AND t.kind = 'step' ORDER BY d.requested_at LIMIT 1`,
      (rows) => rows.length === 1,
    )
    return briefed?.prompt ?? ''
  })

/** Points a ref of the checkout, and its remote's copy where the worktree's base names one, at `commit`. */
const move = (root: string, baseRef: string, commit: string) => {
  git(root, 'update-ref', `refs/heads/${baseRef.replace(/^origin\//, '')}`, commit)
  if (baseRef.startsWith('origin/')) git(root, 'update-ref', `refs/remotes/${baseRef}`, commit)
}

describe('a review reads only the task’s own change, as its pull request does', () => {
  it.live('from where the branch meets the branch it goes into now, after the lead brought in newer work from it', () =>
    Effect.gen(function* () {
      let upstream = ''
      let started = ''
      const brief = yield* reviewed(({ root, worktree }) =>
        Effect.sync(() => {
          started = worktree.baseCommit
          commit(worktree.path, 'retry.txt', 'Retry')
          git(root, 'switch', '-q', '-c', 'upstream', worktree.baseCommit)
          upstream = commit(root, 'upstream.txt', 'Upstream work')
          move(root, worktree.baseRef, upstream)
          git(worktree.path, 'merge', '-q', '--no-edit', worktree.baseRef)
        }),
      )
      assert.include(brief, `See the change with \`git diff ${upstream}\` there`)
      assert.notInclude(brief, `git diff ${started}`)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('with the change below it in a stack, once that one squash-merged and the task goes toward main instead', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      let start = ''
      let lower = ''
      const brief = yield* reviewed(({ root, worktree }) =>
        Effect.gen(function* () {
          start = worktree.baseCommit
          // The change below: a branch of its own off main, which this task's branch started from.
          git(root, 'switch', '-q', '-c', 'lower', start)
          lower = commit(root, 'lower.txt', 'Lower change')
          git(worktree.path, 'reset', '-q', '--hard', lower)
          commit(worktree.path, 'retry.txt', 'Retry')
          // It squash-merged into main as a commit of its own, and the task was retargeted there as Althar does it: toward the
          // default, which is no branch named (`retargetAbove`), its recorded base still the lower.
          git(root, 'switch', '-q', '-c', 'squashed', start)
          // A commit of its own, as a squash merge makes: never the lower commit itself, as one with its message could be.
          const squash = commit(root, 'lower.txt', 'Lower change (#7)')
          assert.notStrictEqual(squash, lower)
          move(root, worktree.baseRef, squash)
          yield* sql`UPDATE workspaces SET base_ref = 'lower', base_commit = ${lower}, toward = NULL WHERE id = ${worktree.id}`
        }),
      )
      // Where the branch meets main, so the lower change, which the pull request into main shows, is read too.
      assert.include(brief, `See the change with \`git diff ${start}\` there`)
      assert.notInclude(brief, `git diff ${lower}`)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('from where it started, where that is newer than the branch it goes into as known here (ADR-034)', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      let newer = ''
      let stale = ''
      const brief = yield* reviewed(({ root, worktree }) =>
        Effect.gen(function* () {
          stale = worktree.baseCommit
          // A next pull request's branch started from main as its host had it, newer than main here.
          git(root, 'switch', '-q', '-c', 'host-main', stale)
          newer = commit(root, 'theirs.txt', 'Newer on the host')
          git(worktree.path, 'reset', '-q', '--hard', newer)
          commit(worktree.path, 'retry.txt', 'Retry')
          yield* sql`UPDATE workspaces SET base_commit = ${newer} WHERE id = ${worktree.id}`
        }),
      )
      assert.include(brief, `See the change with \`git diff ${newer}\` there`)
      assert.notInclude(brief, `git diff ${stale}`)
    }).pipe(Effect.provide(runtime())),
  )
})
