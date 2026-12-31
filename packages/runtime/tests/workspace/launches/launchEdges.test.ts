import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, realpathSync, renameSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Launches } from '../../../src/workspace/launches/launches'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { repository, runtime, until } from '../../support/support'

/*
 * The project run by Althar itself, where launches.test.ts and
 * launchPlaces.test.ts don't go: a repository whose default branch Althar
 * doesn't know.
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

  it.live('opens a terminal in the repository of several it is asked for, by its name or slug, else the first', () =>
    Effect.gen(function* () {
      const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-folder-')))
      for (const name of ['engine', 'frontend']) {
        const root = join(folder, name)
        mkdirSync(root)
        git(root, 'init', '-q', '-b', 'main')
        writeFileSync(join(root, 'README.md'), `# ${name}\n`)
        git(root, 'add', '.')
        git(root, 'commit', '-q', '-m', 'Start')
      }
      const launches = yield* Launches
      const { projectId } = yield* open(folder)
      const at = (repository?: string) =>
        Effect.map(
          launches.terminalFolder({ projectId, taskId: null, ...(repository === undefined ? {} : { repository }) }),
          (one) => one.path,
        )
      assert.strictEqual(yield* at(), join(folder, 'engine'))
      assert.strictEqual(yield* at('frontend'), join(folder, 'frontend'))
      assert.strictEqual(yield* at('Frontend'), join(folder, 'frontend'))
    }).pipe(Effect.provide(runtime())),
  )
})
