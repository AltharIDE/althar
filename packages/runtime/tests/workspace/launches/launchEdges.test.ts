import { execFileSync } from 'node:child_process'
import { mkdirSync, renameSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Fiber } from 'effect'
import { SqlClient } from 'effect/sql'

import { Launches } from '../../../src/workspace/launches/launches'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { withFolder } from '../../../src/workspace/worktrees/bringBack'
import { repository, runtime, until } from '../../support/support'

/*
 * The project run by Althar itself, where launches.test.ts and
 * launchPlaces.test.ts don't go: a repository whose default branch Althar
 * doesn't know, and a folder replaced, or removed, under a run.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })

/** A repository whose package.json runs this as its dev script. */
const running = (dev: string) => {
  const path = repository()
  writeFileSync(join(path, 'package.json'), JSON.stringify({ name: 'meridian', scripts: { dev } }))
  git(path, 'add', '.')
  git(path, 'commit', '-q', '-m', 'Run')
  return path
}

const open = (path: string) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    return yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
  })

describe('running the project', () => {
  it.live('runs a copy of main where the repository’s default branch isn’t known, and says it is on main', () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      const sql = yield* SqlClient.SqlClient
      const { projectId } = yield* open(running('node -e "setInterval(() => {}, 1000)"'))
      yield* sql`UPDATE repository_bindings SET default_base_ref = NULL WHERE project_id = ${projectId as ProjectId}`
      const started = yield* launches.start({ projectId, taskId: null, threadId: null })
      assert.deepInclude(started, { taskId: null, where: 'main', ended: null })
      yield* launches.stop(started.id)
    }).pipe(Effect.provide(runtime())),
  )

  // Not on Windows, where a run is stopped with its job, asked nothing first.
  it.live.skipIf(process.platform === 'win32')('starts anew once the one being stopped is over, rather than giving back that one', () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      // It takes a while to go, as a server that finishes what it is at.
      const { projectId } = yield* open(
        running(
          `node -e "process.on('SIGTERM', () => { for (const at = Date.now(); Date.now() < at + 700;); process.exit() }); console.log('up'); setInterval(() => {}, 1000)"`,
        ),
      )
      const sql = yield* SqlClient.SqlClient
      const first = yield* launches.start({ projectId, taskId: null, threadId: null })
      yield* until(launches.output(first.id), (output) => output.text.split('\n').includes('up'), 'it to be up')
      const [row] = yield* sql<{ pid: number }>`SELECT pid FROM processes WHERE id = ${first.id}`
      const stopping = yield* Effect.forkChild(launches.stop(first.id), { startImmediately: true })
      const second = yield* launches.start({ projectId, taskId: null, threadId: null })
      assert.notStrictEqual(second.id, first.id)
      assert.throws(() => process.kill(-(row?.pid ?? 0), 0), /ESRCH/)
      yield* Fiber.join(stopping)
      assert.deepStrictEqual(
        (yield* launches.ofProject(projectId)).map((launch) => [launch.id, launch.ended]),
        [[second.id, null]],
      )
      yield* launches.stop(second.id)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('starts from a task’s folder once its removal lets go of it, which waits for no start', () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      const projects = yield* Projects
      const { projectId } = yield* open(running('node -e "setInterval(() => {}, 1000)"'))
      const { taskId } = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Add a retry' }),
        projectId,
        title: 'Add a retry',
      })
      // As clean-up removes it: the folder held, a run asked for meanwhile, and what runs from it stopped.
      const starting = yield* withFolder(
        taskId,
        Effect.gen(function* () {
          const start = yield* Effect.forkChild(launches.start({ projectId, taskId, threadId: null }), { startImmediately: true })
          yield* launches.stopAll(projectId, taskId).pipe(Effect.timeout('5 seconds'))
          return start
        }),
      )
      const started = yield* Fiber.join(starting)
      assert.deepInclude(started, { taskId, ended: null })
      yield* launches.stop(started.id)
    }).pipe(Effect.provide(runtime())),
  )

  it.live.skipIf(process.platform === 'win32')('stops a server if another directory replaces its run copy', () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      const { projectId } = yield* open(running(`node -e "console.log('fixture running'); setInterval(() => {}, 1000)"`))
      const started = yield* launches.start({ projectId, taskId: null, threadId: null })
      const { path: folder } = yield* launches.terminalFolder({ projectId, taskId: null, launchId: started.id })
      const sql = yield* SqlClient.SqlClient
      const [row] = yield* sql<{ pid: number }>`SELECT pid FROM processes WHERE id = ${started.id}`
      if (row === undefined) throw new Error('The run has no recorded process')
      // npm needs the original package.json until the dev script itself starts.
      yield* until(launches.output(started.id), (output) => output.text.split('\n').includes('fixture running'), 'the dev script to start')
      renameSync(folder, `${folder}-old`)
      mkdirSync(folder)
      yield* until(sql<{ state: string }>`SELECT state FROM processes WHERE id = ${started.id}`, ([one]) => one?.state === 'killed')
      assert.throws(() => process.kill(row.pid, 0), /ESRCH/)
    }).pipe(Effect.provide(runtime())),
  )
})
