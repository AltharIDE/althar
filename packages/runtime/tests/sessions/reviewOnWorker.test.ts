import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { cpSync, existsSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join, posix } from 'node:path'
import { Readable, Writable } from 'node:stream'

import type { ProjectWorker } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { fakeAgentMain } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../src/store/instance/instance'
import type { RuntimeOptions } from '../../src/store/instance/config'
import type { WorkerExecution } from '../../src/store/plans/workerExecution'
import { Plans } from '../../src/workflow/plans/plans'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import { reviewCopyOf } from '../../src/workspace/worktrees/reviewCopy'
import { briefOf, git } from '../support/conflictsSupport'
import * as Runtime from '../../src/runtime'
import { items, launches, repository, sessionMetas, runtime, until, withWork } from '../support/support'

/*
 * A task on a worker is reviewed there, where its work is (ADR-103): its reviewer starts beside the task's folder on the
 * worker, in a copy of what the round reads. Where the reviewer's agent can't run there, the review runs on the workspace, and
 * its thread says why.
 */

const workerId = 'wrk_' + '8'.repeat(32)

const worker = (reviewerThere: boolean): ProjectWorker => ({
  workerId,
  name: 'build-box',
  providers: reviewerThere ? ['claude-code', 'codex'] : ['claude-code'],
  busy: false,
  readiness: {
    sandbox: { starts: true },
    tools: [{ name: 'git', version: '2.43' }],
    models: [],
    agents: [{ providerId: 'claude-code', starts: true }, ...(reviewerThere ? [{ providerId: 'codex', starts: true }] : [])],
  },
})

/** A fake agent run as the worker would run it, here in `path`: what it commits is the task's, as if sent back. */
const remoteAgent = (path: string, toolPort: number) =>
  Effect.gen(function* () {
    const child = spawn('bun', [fakeAgentMain], { cwd: path, stdio: ['pipe', 'pipe', 'ignore'] })
    const exited = once(child, 'exit')
    const stop = Effect.promise(async () => {
      if (child.exitCode === null && child.signalCode === null) child.kill()
      await exited
    })
    yield* Effect.addFinalizer(() => stop)
    return {
      path,
      toolPort,
      transport: {
        _tag: 'Remote',
        stdin: Writable.toWeb(child.stdin),
        stdout: Readable.toWeb(child.stdout) as ReadableStream<Uint8Array>,
        exited: Effect.promise(() => exited.then(([code, signal]) => ({ code: code as number | null, signal: signal as string | null }))),
        stop,
      },
      checkpoint: Effect.void,
    } satisfies WorkerExecution
  })

const onWorker = (reviewerThere: boolean) => {
  const asked = {
    leads: [] as Array<string>,
    reviewers: [] as Array<{ providerId: string; worktree: string; copy: string; directory: string }>,
    /** Where the worker has each reviewer's copy: a folder of its own, never the workspace's. */
    copies: [] as Array<string>,
  }
  const workers: NonNullable<RuntimeOptions['workers']> = {
    list: () => [worker(reviewerThere)],
    open: (input) => {
      asked.leads.push(input.providerId)
      return remoteAgent(input.worktree, input.toolPort)
    },
    openReviewer: (input) => {
      asked.reviewers.push({ providerId: input.providerId, worktree: input.worktree, copy: input.copy, directory: input.directory })
      const there = join(mkdtempSync(join(tmpdir(), 'althar-worker-')), 'review')
      cpSync(input.copy, there, { recursive: true })
      asked.copies.push(there)
      return remoteAgent(there, input.toolPort)
    },
    // Its work is all on the workspace already: nothing to send.
    pushFrom: () => Effect.succeed('here' as const),
  }
  return { asked, workers }
}

const cards = (projectId: string) =>
  Effect.gen(function* () {
    const snapshot = yield* (yield* Queries).coordinator(projectId)
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

/** A task with a review, placed on the worker, started: done once its card is ready. */
const reviewedOnWorker = (reviewer: string, within?: string) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const instance = yield* Instance
    const plans = yield* Plans
    const sql = yield* SqlClient.SqlClient
    const path = repository()
    if (within !== undefined) {
      mkdirSync(join(path, within), { recursive: true })
      writeFileSync(join(path, within, 'README.md'), '# Within\n')
      git(path, 'add', '.')
      git(path, 'commit', '-q', '-m', 'Within')
    }
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
    if (within !== undefined) yield* sql`UPDATE repository_bindings SET folder = ${within} WHERE project_id = ${project.projectId}`
    const title = 'Check the build [lead:edit] [lead:finish] [review:pass]'
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title,
      description: withWork(title, true),
      draft: true,
    })
    const id = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: task.taskId,
      actorId: instance.personId,
      steps: [
        { key: 'implement', agentId: 'claude-code', model: null, skipped: false },
        { key: 'review', agentId: reviewer, model: null, skipped: false },
      ],
      reason: null,
    })
    yield* plans.start(id, instance.personId, workerId)
    const reviews = sql<{ thread: string; agent: string }>`
    SELECT t.id AS thread, s.agent_id AS agent FROM threads t JOIN provider_sessions s ON s.thread_id = t.id
    WHERE t.task_id = ${task.taskId} AND t.kind = 'step'`
    const [step] = yield* until(reviews, (rows) => rows.length > 0)
    yield* until(cards(project.projectId), (all) => all.some((card) => card.phase === 'ready'))
    const [lead] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId} AND access = 'write'`
    return { lead: lead?.path ?? '', step: step?.thread ?? '' }
  })

const withWorkers = (workers: NonNullable<RuntimeOptions['workers']>) =>
  Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { workers })))

describe('a task’s review on its worker', () => {
  it.live('runs beside the task’s folder there, in a copy of what the round reads', () => {
    const { asked, workers } = onWorker(true)
    return Effect.gen(function* () {
      const { lead, step } = yield* reviewedOnWorker('claude-code')
      assert.deepStrictEqual(asked.leads, ['claude-code'])
      // Opened beside the lead's folder, by its path on the workspace, in a copy of the workspace's review copy of it.
      assert.deepStrictEqual(asked.reviewers, [{ providerId: 'claude-code', worktree: lead, copy: reviewCopyOf(lead), directory: '' }])
      const said = (yield* items(step)).filter((item) => item.kind === 'notice')
      assert.isFalse(said.some((item) => String(item.content.title ?? '').startsWith('Reviewing on the workspace')))
      // It starts there without the branch's own agent settings and hooks.
      const meta = sessionMetas.findLast((one) => one.role === 'reader')
      assert.deepStrictEqual(meta?.options?.withoutRepositorySettings, { folders: asked.copies })
      // Its brief sends it to the copy it starts in there, never to a path of the workspace's, which the worker hasn't.
      const brief = yield* briefOf(step)
      assert.include(brief, 'The change is in the repository you start in')
      assert.notInclude(brief, reviewCopyOf(lead))
      assert.notInclude(brief, lead)
    }).pipe(Effect.provide(withWorkers(workers)))
  })

  it.live('reads the instructions of a project’s folder and its repository by the worker’s own paths', () => {
    const { asked, workers } = onWorker(true)
    return Effect.gen(function* () {
      const { lead } = yield* reviewedOnWorker('claude-code', 'apps/web')
      assert.deepStrictEqual(
        asked.reviewers.map((one) => [one.copy, one.directory]),
        [[reviewCopyOf(lead), 'apps/web']],
      )
      const [there] = asked.copies
      const meta = sessionMetas.findLast((one) => one.role === 'reader')
      assert.deepStrictEqual(meta?.options?.withoutRepositorySettings, {
        // A worker's paths are Linux's, whatever computer the workspace is on.
        folders: [there!, posix.join(there!, 'apps'), posix.join(there!, 'apps', 'web')],
      })
    }).pipe(Effect.provide(withWorkers(workers)))
  })

  it.live('runs on the workspace where the reviewer’s agent can’t run on the worker, and says why', () => {
    const { asked, workers } = onWorker(false)
    return Effect.gen(function* () {
      const { lead, step } = yield* reviewedOnWorker('codex')
      assert.deepStrictEqual(asked.reviewers, [])
      const said = (yield* items(step)).filter(
        (item) => item.kind === 'notice' && String(item.content.title ?? '') === 'Reviewing on the workspace, not on build-box.',
      )
      assert.lengthOf(said, 1)
      // It starts in the folder that holds the copy, in no repository, and is told where the copy is.
      const holds = dirname(reviewCopyOf(lead))
      assert.isTrue(launches.some((one) => one.agentId === 'codex' && one.cwd === holds))
      assert.isFalse(launches.some((one) => one.agentId === 'codex' && one.cwd.startsWith(reviewCopyOf(lead))))
      assert.isFalse(existsSync(join(holds, '.git')))
      assert.include(yield* briefOf(step), `in the folder that holds it, in \`${basename(lead)}\` there`)
      // Its lead's are as they were.
      const leads = launches.findLast((one) => one.agentId === 'claude-code' && one.cwd === lead)
      assert.isUndefined(leads?.options?.withoutRepositorySettings)
    }).pipe(Effect.provide(withWorkers(workers)))
  })

  it.live('runs on the workspace for an agent that reviews from outside the repository, and says so', () => {
    const { asked, workers } = onWorker(true)
    return Effect.gen(function* () {
      const { step } = yield* reviewedOnWorker('codex')
      assert.deepStrictEqual(asked.reviewers, [])
      const said = (yield* items(step)).find((item) => item.kind === 'notice' && String(item.content.title).startsWith('Reviewing on the'))
      assert.include(String(said?.content.description), 'reviews from outside the repository, which it does on the workspace')
    }).pipe(Effect.provide(withWorkers(workers)))
  })
})
