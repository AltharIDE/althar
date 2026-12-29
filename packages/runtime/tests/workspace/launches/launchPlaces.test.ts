import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect, Fiber, Layer, Stream } from 'effect'
import { SqlClient } from 'effect/sql'

import { Coordinator } from '../../../src/coordinator/coordinator'
import { thisDevice } from '../../../src/store/words/device'
import { Instance } from '../../../src/store/instance/instance'
import { Live } from '../../../src/store/instance/live'
import { Launches } from '../../../src/workspace/launches/launches'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, repository, runtime, until } from '../../support/support'

/*
 * Where the project runs, at the edges launches.test.ts doesn't reach: a
 * project of several repositories, one that is a folder of a larger
 * repository, one whose repositories aren't on this computer, and runs that
 * end at once in ways of their own.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })

const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime()))

const open = (path: string) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    return yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
  })

/** A folder holding a repository for each name, each with a dev script that says which it is. */
const folderOf = (...names: ReadonlyArray<string>) => {
  const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-folder-')))
  for (const name of names) {
    const path = join(folder, name)
    mkdirSync(path)
    git(path, 'init', '-q', '-b', 'main')
    writeFileSync(join(path, 'package.json'), JSON.stringify({ name, scripts: { dev: `node -e "console.log('${name}')"` } }))
    git(path, 'add', '.')
    git(path, 'commit', '-q', '-m', 'Start')
  }
  return folder
}

/** The run cards in a thread, as a client reads them. */
const cardsIn = (where: { readonly threadId: string } | { readonly projectId: string }) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const { items } =
      'threadId' in where ? yield* Effect.orDie(queries.thread(where.threadId)) : yield* Effect.orDie(queries.coordinator(where.projectId))
    return items.flatMap((item) => (item.kind === 'run' ? [item.content] : []))
  })

const access = (role: 'coordinator' | 'lead', projectId: string): ToolAccess => ({
  role,
  projectId,
  threadId: 'none',
  sessionId: 'none',
  taskId: null,
})

describe('a project of several repositories', () => {
  it.live('refuses unavailable runnables and one kept for a different repository before fetching a branch', () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      const { personId } = yield* Instance
      const { projectId } = yield* open(folderOf('api', 'web'))
      const docs = yield* launches.keepRunnable({
        projectId,
        name: 'Docs',
        command: 'npm run docs',
        repository: 'web',
        actorId: personId,
      })
      const branch = { projectId, taskId: null, threadId: null, ref: { kind: 'branch' as const, name: 'topic' } }
      assert.deepInclude(yield* Effect.flip(launches.start({ ...branch, runnableId: 'removed' })), {
        why: 'which',
        message: 'The project has nothing like that to run any more.',
      })
      assert.deepInclude(yield* Effect.flip(launches.start({ ...branch, runnableId: docs.id, repository: 'api' })), {
        why: 'which',
        message: "Docs runs in another repository than api, so it can't run on its branch or pull request.",
      })
      assert.deepInclude(yield* Effect.flip(launches.start({ ...branch, repository: 'missing' })), {
        why: 'which',
        message: "There's no repository called missing in the project. Its repositories: api, web.",
      })
      assert.deepStrictEqual(yield* launches.ofProject(projectId), [])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('asks which repository to keep a way to run for, and keeps one named', () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      const instance = yield* Instance
      const { projectId } = yield* open(folderOf('api', 'web'))
      assert.deepInclude(
        yield* Effect.flip(launches.keep({ projectId, run: { command: 'make', setup: null }, actorId: instance.personId })),
        {
          why: 'which',
          message: 'Say which repository it runs, as repository: api, web.',
        },
      )
      assert.deepInclude(
        yield* Effect.flip(launches.keepRunnable({ projectId, name: 'Docs', command: 'npm run docs', actorId: instance.personId })),
        { why: 'which', message: 'Say which repository it runs in, as repository: api, web.' },
      )
      const docs = yield* launches.keepRunnable({
        projectId,
        name: 'Docs',
        command: 'npm run docs',
        repository: 'web',
        actorId: instance.personId,
      })
      assert.deepStrictEqual(docs, { id: docs.id, name: 'Docs', repository: 'web' })
      // A lead keeps one for a repository it names, too.
      assert.match(
        yield* callTool(access('lead', projectId), 'keep_run', { name: 'Tests', command: 'npm test -- --watch', repository: 'api' }),
        /^Kept: Tests runs with `npm test -- --watch`\./,
      )
      assert.deepStrictEqual(
        (yield* launches.runnables(projectId, null)).map((one) => [one.name ?? one.command, one.repository]),
        [
          ['npm run dev', 'api'],
          ['npm run dev', 'web'],
          ['Docs', 'web'],
          ['Tests', 'api'],
        ],
      )
    }).pipe(Effect.provide(withQueries())),
  )

  it.live("lists for a task only what runs in the repositories it changes, and won't run one of another", () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      const projects = yield* Projects
      const instance = yield* Instance
      const { projectId } = yield* open(folderOf('api', 'web'))
      const tests = yield* launches.keepRunnable({
        projectId,
        name: 'Tests',
        command: 'npm test',
        repository: 'api',
        actorId: instance.personId,
      })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Restyle the page',
        repositories: ['web'],
      })
      assert.deepStrictEqual(
        (yield* launches.runnables(projectId, task.taskId)).map((one) => [one.command, one.repository]),
        [['npm run dev', 'web']],
      )
      assert.deepInclude(yield* Effect.flip(launches.start({ projectId, taskId: task.taskId, runnableId: tests.id, threadId: null })), {
        why: 'elsewhere',
        message: 'The task has no worktree of its repository here to run it in.',
      })
      // Of the default branch, with another repository named, the same.
      assert.deepInclude(
        yield* Effect.flip(launches.start({ projectId, taskId: null, runnableId: tests.id, repository: 'web', threadId: null })),
        { why: 'elsewhere', message: `Its repository has no copy on ${thisDevice()} to run it in.` },
      )
    }).pipe(Effect.provide(withQueries())),
  )
})

describe('a project that is a folder of a larger repository', () => {
  it.live('runs from that folder, in a copy of the whole repository', () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      const instance = yield* Instance
      const root = repository()
      const app = join(root, 'apps', 'web')
      mkdirSync(app, { recursive: true })
      writeFileSync(join(app, 'index.html'), '<h1>Meridian</h1>\n')
      git(root, 'add', '.')
      git(root, 'commit', '-q', '-m', 'Add the web app')
      const { projectId } = yield* open(app)
      const threadId = yield* (yield* Coordinator).thread(projectId)
      // It waits a moment after it prints, so what it printed is read before it ends: in Node, which a POSIX shell and
      // cmd.exe both run, so it prints the folder as this system writes it.
      yield* launches.keep({
        projectId,
        run: { command: 'node -e "console.log(process.cwd()); setTimeout(() => {}, 300)"', setup: null },
        actorId: instance.personId,
      })
      const started = yield* launches.start({ projectId, taskId: null, threadId })
      const [card] = yield* until(cardsIn({ projectId }), (all) => all[0]?.ended != null)
      assert.strictEqual(card?.launchId, started.id)
      // It printed where it ran: the project's folder, in Althar's copy of the default branch, not the person's checkout.
      const last = String((card?.ended as { last?: string } | undefined)?.last ?? '')
      assert.isTrue(last.endsWith(join('apps', 'web')), last)
      assert.include(last, `${join('.run', '')}`)
      assert.notInclude(last, root)
    }).pipe(Effect.provide(withQueries())),
  )
})

describe('a project whose repositories are not on this computer', () => {
  it.live('has nothing to run, keep or list there, and says so', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const launches = yield* Launches
      const instance = yield* Instance
      const { projectId } = yield* open(repository())
      // Its repository is known only on another computer.
      yield* sql`DELETE FROM repository_locations WHERE project_id = ${projectId}`
      assert.deepInclude(yield* Effect.flip(launches.start({ projectId, taskId: null, threadId: null })), {
        why: 'elsewhere',
        message: `The project has no repository on ${thisDevice()} to run.`,
      })
      assert.deepInclude(
        yield* Effect.flip(launches.keep({ projectId, run: { command: 'make', setup: null }, actorId: instance.personId })),
        {
          why: 'elsewhere',
          message: `The project has no repository on ${thisDevice()} to keep a way to run.`,
        },
      )
      assert.deepInclude(
        yield* Effect.flip(launches.keepRunnable({ projectId, name: 'Docs', command: 'make docs', actorId: instance.personId })),
        { why: 'elsewhere', message: `The project has no repository on ${thisDevice()} to run it in.` },
      )
      assert.lengthOf(yield* launches.runnables(projectId, null), 0)
      assert.strictEqual(
        yield* callTool(access('coordinator', projectId), 'run_project', { run: 'Docs' }),
        'The project runs nothing called Docs. The project has nothing to run that Althar can tell.',
      )
    }).pipe(Effect.provide(withQueries())),
  )
})

describe('a run that ends at once', () => {
  it.live("can't run what only the person's own checkout says how to run, not the default branch", () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      const path = repository()
      // Not committed: the default branch's copy has no package.json.
      writeFileSync(join(path, 'package.json'), JSON.stringify({ scripts: { dev: 'node serve.js' } }))
      const { projectId } = yield* open(path)
      assert.deepStrictEqual(
        (yield* launches.runnables(projectId, null)).map((one) => one.command),
        ['npm run dev'],
      )
      const refused = yield* Effect.flip(launches.start({ projectId, taskId: null, threadId: null }))
      assert.deepInclude(refused, { why: 'unknown' })
      assert.match(
        (refused as { message: string }).message,
        /^Althar can't tell how althar-repo-\w+ runs: it has no dev, start or serve script/,
      )
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('says it is gone from the list as another is asked for, though that one can’t start', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const launches = yield* Launches
        const path = repository()
        writeFileSync(join(path, 'package.json'), JSON.stringify({ scripts: { dev: 'exit 0' } }))
        git(path, 'add', '.')
        git(path, 'commit', '-q', '-m', 'Run')
        const { projectId } = yield* open(path)
        yield* launches.start({ projectId, taskId: null, threadId: null })
        yield* until(launches.ofProject(projectId), (all) => all[0]?.ended != null)
        // Its default branch has nothing to run any more, only the person's checkout.
        git(path, 'rm', '-q', '--cached', 'package.json')
        git(path, 'commit', '-q', '-m', 'Nothing to run')
        const told: Array<number> = []
        const listening = yield* Effect.forkScoped(
          Stream.runForEach(yield* (yield* Live).subscribe, (event) =>
            Effect.sync(() => event._tag === 'Launches' && told.push(event.launches.length)),
          ),
        )
        yield* Effect.flip(launches.start({ projectId, taskId: null, threadId: null }))
        assert.lengthOf(yield* launches.ofProject(projectId), 0)
        yield* until(
          Effect.sync(() => told),
          (all) => all.at(-1) === 0,
        )
        yield* Fiber.interrupt(listening)
      }),
    ).pipe(Effect.provide(withQueries())),
  )

  // Not on Windows, which ends a process by no signal.
  it.live.skipIf(process.platform === 'win32')('says which signal killed one, and that it crashed where it did', () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      const instance = yield* Instance
      const { projectId } = yield* open(repository())
      yield* launches.keep({ projectId, run: { command: 'kill -9 $$', setup: null }, actorId: instance.personId })
      assert.match(
        yield* callTool(access('coordinator', projectId), 'run_project', {}),
        /^`kill -9 \$\$` in a fresh copy of the default branch ended at once, killed by SIGKILL, and printed nothing, on stdout or stderr\.\n/,
      )
      for (const ended of yield* launches.ofProject(projectId)) yield* launches.clear(ended.id)
      // What it runs crashing under the shell: the shell says so by its exit code, where it doesn't become what it runs.
      yield* launches.keep({
        projectId,
        run: { command: `node -e "process.kill(process.pid, 'SIGSEGV')"`, setup: 'true' },
        actorId: instance.personId,
      })
      assert.match(
        yield* callTool(access('coordinator', projectId), 'run_project', {}),
        /ended at once, (with exit code 139: )?killed by SIGSEGV, so it crashed/,
      )
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('says how one that printed nothing ended, with no last line', () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      const instance = yield* Instance
      const projects = yield* Projects
      const { projectId } = yield* open(repository())
      // In a task's thread, its card says it ended by itself, with nothing printed to show: `exit 0`, as both a POSIX shell
      // and cmd.exe read it.
      const task = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId, title: 'Quiet' })
      yield* launches.keep({ projectId, run: { command: 'exit 0', setup: null }, actorId: instance.personId })
      yield* launches.start({ projectId, taskId: task.taskId, threadId: task.threadId })
      const [card] = yield* until(cardsIn({ threadId: task.threadId }), (all) => all[0]?.ended != null)
      assert.deepInclude(card?.ended as object, { code: 0, stopped: false, last: null })
    }).pipe(Effect.provide(withQueries())),
  )

  // Not on Windows, whose shell names a command's variables another way.
  it.live.skipIf(process.platform === 'win32')('keeps no secret a command line gives on record, though it runs with it', () =>
    Effect.gen(function* () {
      const launches = yield* Launches
      const instance = yield* Instance
      const projects = yield* Projects
      const sql = yield* SqlClient.SqlClient
      const { projectId } = yield* open(repository())
      const task = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId, title: 'Keyed' })
      const checking = (name: string) => `${name}=made-up node -e "process.exit(process.env.${name} === 'made-up' ? 0 : 3)"`
      const run = { command: checking('SHOP_API_KEY'), setup: checking('SHOP_PASSWORD') }
      yield* launches.keep({ projectId, run, actorId: instance.personId })
      const started = yield* launches.start({ projectId, taskId: task.taskId, threadId: null })
      assert.strictEqual(started.command, run.command)
      yield* until(launches.ofProject(projectId), (all) => all[0]?.ended?.code === 0)
      const kept = yield* sql<{ purpose: string; args: string }>`
        SELECT purpose, args_redacted AS args FROM processes WHERE purpose IN ('run', 'setup') ORDER BY purpose`
      assert.deepStrictEqual(
        kept.map(({ purpose, args }) => [purpose, (JSON.parse(args) as Array<string>).join(' ').match(/SHOP_\w+=\S+/g)]),
        [
          // Its setup goes first, in the same line.
          ['run', ['SHOP_PASSWORD=[REDACTED]', 'SHOP_API_KEY=[REDACTED]']],
          ['setup', ['SHOP_PASSWORD=[REDACTED]']],
        ],
      )
      assert.notInclude(kept.map(({ args }) => args).join(), '=made-up')
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('brings back a worktree deleted by hand, and runs in it', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const launches = yield* Launches
      const projects = yield* Projects
      const instance = yield* Instance
      const { projectId } = yield* open(repository())
      const task = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId, title: 'Gone' })
      yield* launches.keepRunnable({ projectId, name: 'Echo', command: 'echo hello', actorId: instance.personId })
      const [worktree] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId}`
      rmSync(worktree?.path ?? '', { recursive: true, force: true })
      // Its folder comes back first, as it would for its agent (folders and runs, ADR-056), and the run goes on there.
      assert.include(yield* callTool(access('coordinator', projectId), 'run_project', { task: 'gone', run: 'Echo' }), 'hello')
      assert.isTrue(existsSync(worktree?.path ?? ''))
    }).pipe(Effect.provide(withQueries())),
  )

  it.live("tells an agent Althar couldn't run it where the task's worktree can't come back", () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const launches = yield* Launches
      const projects = yield* Projects
      const instance = yield* Instance
      const { projectId } = yield* open(repository())
      const task = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId, title: 'Gone' })
      yield* launches.keepRunnable({ projectId, name: 'Echo', command: 'echo hello', actorId: instance.personId })
      const [worktree] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId}`
      // Gone, and something else is where it goes: it can't be brought back.
      rmSync(worktree?.path ?? '', { recursive: true, force: true })
      writeFileSync(worktree?.path ?? '', 'not a folder')
      // Said as it failed, not only that it did: its shell's own words, which differ by platform (ENOENT on Windows).
      assert.match(
        yield* callTool(access('coordinator', projectId), 'run_project', { task: 'gone', run: 'Echo' }),
        /wouldn't start: |isn't installed, or isn't on /u,
      )
      // Nothing is left running.
      assert.lengthOf(yield* launches.ofProject(projectId), 0)
    }).pipe(Effect.provide(withQueries())),
  )
})
