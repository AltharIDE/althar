import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Fiber, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { COMPOSE, composeOf } from '../../../src/kit/machine/machine'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { recordedOf } from '../../../src/workspace/launches/recordedSetup'
import { type SetUp, setUpOf as setUpIn, Setups } from '../../../src/workspace/launches/setups'
import { tornWords, workerTornDown } from '../../../src/workspace/launches/teardowns'
import { Projects } from '../../../src/workspace/projects/projects'
import { FolderCleanup } from '../../../src/workflow/tasks/folderCleanup'
import { LeftBehind } from '../../../src/workflow/tasks/leftBehind'
import { Runs } from '../../../src/workflow/runs/runs'
import { Instance } from '../../../src/store/instance/instance'
import { Launches } from '../../../src/workspace/launches/launches'
import { Sessions } from '../../../src/sessions/sessions'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, items, lastSession, repository, runtime, settle, until } from '../../support/support'

/*
 * A teardown beside a repository's setup (ADR-023): what undoes what the
 * setup started outside the task's folder, as a Compose stack, recorded by a
 * lead or by the person and run in each task's folder just before it goes,
 * with the stack name that folder gives everything started in it. Althar
 * offers none of its own; one that fails or runs out of time is said in the
 * task's thread, and the folder goes all the same.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd, encoding: 'utf8' })

/** A command that writes, to `file` outside the task's folder, the folder it runs in and the stack it is given. */
const noted = (file: string) =>
  `node -e "require('fs').writeFileSync(${JSON.stringify(file).replaceAll('"', "'")}, process.cwd() + '\\n' + (process.env.${COMPOSE} ?? ''))"`

/** A command that adds a line to `file`, outside the task's folder: the folder it runs in and the stack it is given. */
const tallied = (file: string) =>
  `node -e "require('fs').appendFileSync(${JSON.stringify(file).replaceAll('"', "'")}, process.cwd() + ' ' + (process.env.${COMPOSE} ?? '') + '\\n')"`

/** A command that says it began, in `notes`, outside the task's folder, and ends once `go` is there. */
const untilTold = (notes: string) => {
  const at = (name: string) => JSON.stringify(join(notes, name)).replaceAll('"', "'")
  return `node -e "const fs = require('fs'); fs.writeFileSync(${at('begun')}, ''); setInterval(() => { if (fs.existsSync(${at('go')})) process.exit(0) }, 50)"`
}

/** A setup that says it began, in `notes`, with its process, and never ends by itself: every line of it, however long it is let run. */
const endless = (notes: string) => {
  const begun = JSON.stringify(join(notes, 'begun')).replaceAll('"', "'")
  return `node -e "require('fs').writeFileSync(${begun}, String(process.pid)); setInterval(() => {}, 1000)"`
}

/** A teardown that says, in `notes`, whether the setup `endless` began still runs as it starts. */
const seesSetup = (notes: string) => {
  const at = (name: string) => JSON.stringify(join(notes, name)).replaceAll('"', "'")
  return `node -e "const fs = require('fs'); let up = 'running'; try { process.kill(Number(fs.readFileSync(${at('begun')}, 'utf8')), 0) } catch { up = 'stopped' } fs.appendFileSync(${at('torn')}, up + '\\n')"`
}

/** The lines `tallied` left, none where it never ran. */
const tally = (file: string) =>
  existsSync(file)
    ? readFileSync(file, 'utf8')
        .split('\n')
        .filter((line) => line !== '')
    : []

/** Where a test's commands leave what they saw, outside every task's folder. */
const outside = () => realpathSync(mkdtempSync(join(tmpdir(), 'althar-teardown-')))

/** Once a setup `endless` began. */
const begun = (notes: string) =>
  until(
    Effect.sync(() => [existsSync(join(notes, 'begun')) ? readFileSync(join(notes, 'begun'), 'utf8') : '']),
    ([pid]) => pid !== undefined && pid !== '',
  )

/** Opens a repository as a project, keeps the setup given as the person's where there is one, and makes a task in it. */
const taskWith = (
  setup: { readonly copy: Array<string>; readonly commands: Array<string>; readonly teardown?: Array<string> } | null,
  settled = true,
) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const path = repository()
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
    const [bound] = yield* projects.repositories(project.projectId)
    if (setup !== null) yield* projects.setRepository({ projectId: project.projectId, repositoryId: bound?.id ?? '', setup })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', { title: 'Retry checkout' }),
      projectId: project.projectId,
      title: 'Retry checkout',
    })
    if (settled) yield* setUpOf(task.taskId)
    const lead: ToolAccess = { role: 'lead', projectId: project.projectId, threadId: task.threadId, sessionId: 'none', taskId: task.taskId }
    return { path, project, task, lead, repositoryId: bound?.id ?? '' }
  })

/** How the task's worktree was set up, once it has been. */
const setUpOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* until(
      sql<{ setup: string | null }>`SELECT setup FROM folders WHERE task_id = ${taskId}`,
      (rows) => rows.length > 0 && rows.every((one) => setUpIn(one.setup) !== null),
    )
    return JSON.parse(row?.setup ?? 'null') as SetUp
  })

/** The task finished: merged, a week ago, so its folder goes as the next sweep runs. */
const finish = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const at = new Date(Date.now() - 7 * 86_400_000).toISOString()
    yield* sql`UPDATE folders SET branched_at = ${at} WHERE task_id = ${taskId}`
    yield* sql`UPDATE tasks SET state = 'done', settled_at = ${at} WHERE id = ${taskId}`
    yield* (yield* FolderCleanup).sweep
  })

/** The task's worktrees, its first and each change's, in the order they were made. */
const worktreesOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ id: string; name: string | null; path: string; kind: string | null; state: string }>`
      SELECT id, name, path, kind, state FROM folders WHERE task_id = ${taskId} ORDER BY created_at, rowid`
  })

/** The person moves the task, or one change of it, between a worktree and Local. */
const move = (taskId: string, to: 'worktree' | 'checkout', change?: string) =>
  Effect.gen(function* () {
    return yield* (yield* Runs).move({
      envelope: yield* Runtime.envelope('task.move', { taskId, to }),
      taskId,
      to,
      ...(change === undefined ? {} : { change }),
    })
  })

const recordedIn = (projectId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{
      recordedSetup: string | null
    }>`SELECT recorded_setup FROM repository_bindings WHERE project_id = ${projectId}`
    return recordedOf(row?.recordedSetup ?? null)
  })

const warnings = (threadId: string) =>
  Effect.map(items(threadId), (rows) =>
    rows.flatMap((item) =>
      item.kind === 'notice' && item.content.severity === 'warning'
        ? [{ title: String(item.content.title), details: typeof item.content.details === 'string' ? item.content.details : '' }]
        : [],
    ),
  )

const withCleanup = (more: Parameters<typeof runtime>[2] = {}) =>
  Queries.layer.pipe(Layer.provideMerge(runtime(undefined, undefined, more)))

/** What `withCleanup` gives, on a store and folders of its own, to open again. */
const withCleanupOn = (file: string, worktreeRoot: string) => () =>
  Queries.layer.pipe(Layer.provideMerge(runtime(file, undefined, { worktreeRoot })))

describe('a task’s folder going', () => {
  it.live('runs the recorded teardown in it first, with the stack its setup was given, and says nothing where it went through', () =>
    Effect.gen(function* () {
      const notes = outside()
      const { task } = yield* taskWith({ copy: [], commands: [noted(join(notes, 'setup'))], teardown: [noted(join(notes, 'teardown'))] })
      const stack = composeOf(dirname(task.worktree))
      assert.match(stack, /^[a-z0-9][a-z0-9_-]*-retry-checkout$/)
      // Its setup and its teardown start in the repository's folder, given the stack its task's folder names.
      const seen = `${realpathSync(task.worktree)}\n${stack}`
      assert.strictEqual(readFileSync(join(notes, 'setup'), 'utf8'), seen)
      assert.isFalse(existsSync(join(notes, 'teardown')))

      yield* finish(task.taskId)
      assert.strictEqual(readFileSync(join(notes, 'teardown'), 'utf8'), seen)
      assert.isFalse(existsSync(task.worktree))
      assert.deepStrictEqual(yield* warnings(task.threadId), [])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('that has no teardown recorded runs none: Althar offers none of its own', () =>
    Effect.gen(function* () {
      const notes = outside()
      const { task } = yield* taskWith({ copy: [], commands: [noted(join(notes, 'setup'))] })
      // A Compose file it has, committed, says nothing of what undoes it.
      writeFileSync(join(task.worktree, 'compose.yaml'), 'services: {}\n')
      git(task.worktree, 'add', 'compose.yaml')
      git(task.worktree, 'commit', '-q', '-m', 'Add a Compose file')
      yield* finish(task.taskId)
      assert.isFalse(existsSync(task.worktree))
      // Its setup ran, and nothing else of Althar's as it went.
      const sql = yield* SqlClient.SqlClient
      const started = yield* sql<{ id: string }>`SELECT id FROM processes WHERE purpose = 'setup'`
      assert.lengthOf(started, 1)
      assert.deepStrictEqual(yield* warnings(task.threadId), [])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('goes all the same where the teardown fails, and its thread says so, with what it printed', () =>
    Effect.gen(function* () {
      const failing = `node -e "console.error('network in use');process.exit(3)"`
      const { path, task } = yield* taskWith({ copy: [], commands: [], teardown: [failing] })
      yield* finish(task.taskId)
      assert.isFalse(existsSync(task.worktree))
      const [said] = yield* warnings(task.threadId)
      assert.strictEqual(
        said?.title,
        `${basename(path)}’s teardown failed with exit code 3, so what its setup started may still be running.`,
      )
      assert.include(said?.details ?? '', failing)
      assert.include(said?.details ?? '', 'network in use')
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('goes all the same where the teardown runs out of time, which is stopped', () =>
    Effect.gen(function* () {
      const { path, task } = yield* taskWith({ copy: [], commands: [], teardown: [`node -e "setInterval(() => {}, 1000)"`] })
      yield* finish(task.taskId)
      assert.isFalse(existsSync(task.worktree))
      const [said] = yield* warnings(task.threadId)
      assert.strictEqual(
        said?.title,
        `${basename(path)}’s teardown ran out of time and was stopped, so what its setup started may still be running.`,
      )
    }).pipe(Effect.provide(withCleanup({ setups: { teardownWithin: Duration.millis(500) } }))),
  )

  it.live('stays where the teardown wrote a file there nobody was told of, and goes once the person removes it knowing', () =>
    Effect.gen(function* () {
      const { task } = yield* taskWith({ copy: [], commands: [], teardown: [`node -e "require('fs').writeFileSync('dump.sql', 'kept')"`] })
      yield* finish(task.taskId)
      assert.strictEqual(readFileSync(join(task.worktree, 'dump.sql'), 'utf8'), 'kept')
      const cleanup = yield* FolderCleanup
      const personId = (yield* Instance).personId
      const refused = yield* Effect.flip(cleanup.remove(task.taskId, null, personId))
      assert.deepInclude(refused, { _tag: 'ChangedSinceSeen', what: 'folder' })
      yield* cleanup.remove(task.taskId, { why: 'uncommitted', count: 1 }, personId)
      assert.isFalse(existsSync(task.worktree))
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('goes as the person removes it while the sweep tears another down', () =>
    Effect.gen(function* () {
      const notes = outside()
      const slow = yield* taskWith({ copy: [], commands: [], teardown: [untilTold(notes)] })
      const other = yield* taskWith({ copy: [], commands: [] })
      const sweeping = yield* Effect.forkChild(finish(slow.task.taskId))
      yield* until(
        Effect.sync(() => [existsSync(join(notes, 'begun'))]),
        ([begun]) => begun === true,
      )
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE tasks SET state = 'done', settled_at = ${new Date().toISOString()} WHERE id = ${other.task.taskId}`
      yield* (yield* FolderCleanup).remove(other.task.taskId, null, (yield* Instance).personId).pipe(Effect.timeout(Duration.seconds(20)))
      assert.isFalse(existsSync(other.task.worktree))
      assert.isTrue(existsSync(slow.task.worktree))
      writeFileSync(join(notes, 'go'), '')
      yield* Fiber.join(sweeping)
      assert.isFalse(existsSync(slow.task.worktree))
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('a setup still under way as its task’s folder goes', () => {
  /** A task whose folder's setup is under way, in a repository with a teardown. */
  const settingUp = Effect.gen(function* () {
    const notes = outside()
    const made = yield* taskWith({ copy: [], commands: [endless(notes)], teardown: [seesSetup(notes)] }, false)
    yield* begun(notes)
    return { ...made, notes }
  })
  /** How its setup ended, as its thread and its process say. */
  const ended = (threadId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [ran] = yield* sql<{ state: string }>`SELECT state FROM processes WHERE purpose = 'setup' ORDER BY rowid`
      const [item] = (yield* items(threadId)).flatMap((row) => (row.kind === 'setup' ? [row.content.ended] : []))
      return { state: ran?.state, item }
    })

  it.live('is stopped, then torn down, as the sweep removes it', () =>
    Effect.gen(function* () {
      const { task, notes } = yield* settingUp
      yield* finish(task.taskId)
      assert.isFalse(existsSync(task.worktree))
      assert.deepStrictEqual(tally(join(notes, 'torn')), ['stopped'])
      const { state, item } = yield* ended(task.threadId)
      assert.strictEqual(state, 'killed')
      assert.deepInclude(item as object, { code: null, stopped: true })
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('is stopped, then torn down, as the person removes it', () =>
    Effect.gen(function* () {
      const { task, notes } = yield* settingUp
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE tasks SET state = 'done', settled_at = ${new Date().toISOString()} WHERE id = ${task.taskId}`
      yield* (yield* FolderCleanup).remove(task.taskId, null, (yield* Instance).personId)
      assert.isFalse(existsSync(task.worktree))
      assert.deepStrictEqual(tally(join(notes, 'torn')), ['stopped'])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('is stopped, then torn down, as it moves to Local', () =>
    Effect.gen(function* () {
      const { path, task, notes } = yield* settingUp
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'moved' })
      assert.isFalse(existsSync(task.worktree))
      assert.deepStrictEqual(tally(join(notes, 'torn')), ['stopped'])
      const [folder] = yield* worktreesOf(task.taskId)
      assert.deepInclude(folder, { kind: 'checkout', path })
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('is stopped as the task settles, and torn down as its folder goes later', () =>
    Effect.gen(function* () {
      const { task, notes } = yield* settingUp
      const sql = yield* SqlClient.SqlClient
      // One that waits for it, as its lead's turn does, never begins either.
      yield* (yield* Setups).begin(task.taskId)
      yield* sql`UPDATE tasks SET state = 'done', settled_at = ${new Date().toISOString()} WHERE id = ${task.taskId}`
      yield* (yield* LeftBehind).settled(task.taskId)
      yield* until(ended(task.threadId).pipe(Effect.map((one) => [one])), ([one]) => one?.state === 'killed' && one.item !== null)
      yield* settle()
      assert.lengthOf(
        (yield* items(task.threadId)).filter((item) => item.kind === 'setup'),
        1,
      )
      assert.deepStrictEqual(tally(join(notes, 'torn')), [])
      assert.isTrue(existsSync(task.worktree))
      yield* finish(task.taskId)
      assert.isFalse(existsSync(task.worktree))
      assert.deepStrictEqual(tally(join(notes, 'torn')), ['stopped'])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('is torn down as its folder goes after Althar quit during it', () =>
    Effect.gen(function* () {
      const profile = realpathSync(mkdtempSync(join(tmpdir(), 'althar-profile-')))
      const again = withCleanupOn(join(profile, 'althar.sqlite'), join(profile, 'worktrees'))
      const { task, notes } = yield* settingUp.pipe(Effect.provide(again()))
      yield* Effect.gen(function* () {
        yield* finish(task.taskId)
        assert.isFalse(existsSync(task.worktree))
        assert.deepStrictEqual(tally(join(notes, 'torn')), ['stopped'])
      }).pipe(Effect.provide(again()))
    }),
  )
})

describe('a move to Local whose worktree is torn down', () => {
  const branchOf = (path: string) => git(path, 'rev-parse', '--abbrev-ref', 'HEAD').trim()
  const kept = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [row] = yield* sql<{ kind: string | null; movingTo: string | null; returnsTo: string | null }>`
        SELECT kind, moving_to, returns_to FROM folders WHERE task_id = ${taskId}`
      return row ?? assert.fail('no folder')
    })
  const tearing = (notes: string) =>
    until(
      Effect.sync(() => [existsSync(join(notes, 'begun'))]),
      ([there]) => there === true,
    )

  it.live('leaves the person’s checkout as it was where Althar quits meanwhile, and carries on from there the next time', () =>
    Effect.gen(function* () {
      const notes = outside()
      const profile = realpathSync(mkdtempSync(join(tmpdir(), 'althar-profile-')))
      const again = withCleanupOn(join(profile, 'althar.sqlite'), join(profile, 'worktrees'))
      const { path, task, branch } = yield* Effect.gen(function* () {
        const made = yield* taskWith({ copy: [], commands: [], teardown: [untilTold(notes)] })
        const branch = branchOf(made.task.worktree)
        yield* Effect.forkChild(move(made.task.taskId, 'checkout'))
        yield* tearing(notes)
        // Not switched before its worktree is ready to go, with what the checkout goes back to kept already.
        assert.strictEqual(branchOf(made.path), 'main')
        assert.deepStrictEqual(yield* kept(made.task.taskId), { kind: null, movingTo: 'checkout', returnsTo: 'main' })
        return { ...made, branch }
      }).pipe(Effect.provide(again()))
      assert.strictEqual(branchOf(path), 'main')
      assert.strictEqual(branchOf(task.worktree), branch)

      writeFileSync(join(notes, 'go'), '')
      yield* Effect.gen(function* () {
        yield* (yield* Runs).checkoutsMoved
        yield* until(
          Effect.map(kept(task.taskId), (row) => [row]),
          ([row]) => row?.kind === 'checkout',
        )
        assert.deepStrictEqual(yield* kept(task.taskId), { kind: 'checkout', movingTo: null, returnsTo: 'main' })
        assert.strictEqual(branchOf(path), branch)
        yield* until(
          Effect.sync(() => [existsSync(task.worktree)]),
          ([there]) => there === false,
        )
      }).pipe(Effect.provide(again()))
    }),
  )

  it.live('gives the person’s own branch back though Althar stopped just as the checkout had switched', () =>
    Effect.gen(function* () {
      const { path, task } = yield* taskWith({ copy: [], commands: [] })
      const branch = branchOf(task.worktree)
      const sql = yield* SqlClient.SqlClient
      git(path, 'switch', '-q', '-c', 'mine')
      // As a move cut short there leaves them.
      yield* sql`UPDATE folders SET moving_to = 'checkout', returns_to = 'mine' WHERE task_id = ${task.taskId}`
      git(task.worktree, 'switch', '-q', '--detach')
      git(path, 'switch', '-q', branch)
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'moved' })
      assert.deepStrictEqual(yield* kept(task.taskId), { kind: 'checkout', movingTo: null, returnsTo: 'mine' })
      assert.isFalse(existsSync(task.worktree))
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('puts a worktree back on its branch where Althar stopped before the checkout had switched', () =>
    Effect.gen(function* () {
      const { path, task } = yield* taskWith({ copy: [], commands: [] })
      const branch = branchOf(task.worktree)
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE folders SET moving_to = 'checkout', returns_to = 'main' WHERE task_id = ${task.taskId}`
      git(task.worktree, 'switch', '-q', '--detach')
      writeFileSync(join(path, 'README.md'), 'changed by the person\n')
      assert.strictEqual((yield* move(task.taskId, 'checkout')).kind, 'waits')
      assert.strictEqual(branchOf(task.worktree), branch)
      assert.strictEqual(branchOf(path), 'main')
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('waits where the person changed their checkout meanwhile, its worktree set up again', () =>
    Effect.gen(function* () {
      const notes = outside()
      const setups = join(notes, 'setups')
      const { path, task } = yield* taskWith({ copy: [], commands: [tallied(setups)], teardown: [untilTold(notes)] })
      const branch = branchOf(task.worktree)
      const moving = yield* Effect.forkChild(move(task.taskId, 'checkout'))
      yield* tearing(notes)
      writeFileSync(join(path, 'README.md'), 'changed by the person\n')
      writeFileSync(join(notes, 'go'), '')
      assert.strictEqual((yield* Fiber.join(moving)).kind, 'waits')
      assert.strictEqual(branchOf(path), 'main')
      assert.strictEqual(branchOf(task.worktree), branch)
      assert.strictEqual(readFileSync(join(path, 'README.md'), 'utf8'), 'changed by the person\n')
      yield* until(
        Effect.sync(() => [tally(setups).length]),
        ([ran]) => ran === 2,
      )
      yield* setUpOf(task.taskId)
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('a teardown that didn’t go through', () => {
  it('is said as it ended: one Althar couldn’t start apart from one stopped as it ran', () => {
    const said = (ran: { code: number | null; timedOut: boolean; started: boolean }) => tornWords('kestrel-api', ran)
    assert.strictEqual(
      said({ code: null, timedOut: false, started: false }),
      'kestrel-api’s teardown couldn’t start, so what its setup started may still be running.',
    )
    assert.strictEqual(
      said({ code: null, timedOut: false, started: true }),
      'kestrel-api’s teardown didn’t finish, so what its setup started may still be running.',
    )
    // On a worker, there.
    assert.strictEqual(
      tornWords('kestrel-api', { code: null, timedOut: true, started: true }, 'Hermes'),
      'kestrel-api’s teardown on Hermes ran out of time and was stopped, so what its setup started there may still be running.',
    )
  })
})

describe('a teardown a worker ran as it let a task’s folder go', () => {
  it.live('is said in the task’s thread where it didn’t go through, naming the worker, with the teardown and what it printed', () =>
    Effect.gen(function* () {
      const teardown = 'docker compose down --volumes'
      const { path, task } = yield* taskWith({ copy: [], commands: [], teardown: [teardown] })
      const sql = yield* SqlClient.SqlClient
      const [folder] = yield* sql<{ id: string; projectId: string }>`SELECT id, project_id FROM folders WHERE task_id = ${task.taskId}`
      if (folder === undefined) return assert.fail('The task should have a folder')
      const workerId = 'wrk_' + '1'.repeat(32)
      const ran = (code: number, timedOut = false) => ({
        projectId: folder.projectId,
        folderId: folder.id,
        repositories: [{ folderId: folder.id, code, timedOut, printed: 'network in use\nPASSWORD=made-up' }],
      })
      // One that went through says nothing, as here.
      yield* workerTornDown(workerId, [ran(0)])
      assert.deepStrictEqual(yield* warnings(task.threadId), [])
      yield* workerTornDown(workerId, [ran(1)])
      const [said] = yield* warnings(task.threadId)
      assert.match(
        said?.title ?? '',
        new RegExp(`^${basename(path)}’s teardown on .+ failed with exit code 1, so what its setup started there may still be running\\.$`),
      )
      assert.include(said?.details ?? '', teardown)
      assert.include(said?.details ?? '', 'network in use\nPASSWORD=[REDACTED]')
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('a stack the task’s other changes still work beside', () => {
  it.live('stays as one change is kept together with another or dropped, and goes with the last of them', () =>
    Effect.gen(function* () {
      const notes = outside()
      const file = join(notes, 'teardown')
      const { task, lead } = yield* taskWith({ copy: [], commands: [], teardown: [tallied(file)] })
      yield* callTool(lead, 'start_change', { name: 'Lane heights' })
      yield* callTool(lead, 'start_change', { name: 'Docs' })
      yield* setUpOf(task.taskId)
      const seen = `${realpathSync(task.worktree)} ${composeOf(dirname(task.worktree))}`
      const [first, heights, docs] = yield* worktreesOf(task.taskId)
      // All three side by side in the task's folder, so one stack.
      assert.strictEqual(dirname(heights?.path ?? ''), dirname(task.worktree))
      assert.strictEqual(dirname(docs?.path ?? ''), dirname(task.worktree))

      assert.include(yield* callTool(lead, 'join_changes', { change: 'Lane heights' }), 'Kept “Lane heights” together')
      assert.isFalse(existsSync(heights?.path ?? ''))
      assert.deepStrictEqual(tally(file), [])
      assert.include(yield* callTool(lead, 'remove_part', { part: 'folder', name: 'Docs', why: 'Not needed.' }), 'Dropped “Docs”')
      assert.isFalse(existsSync(docs?.path ?? ''))
      assert.deepStrictEqual(tally(file), [])

      // The last goes as the task's folder is removed: the stack goes with it, once.
      yield* finish(task.taskId)
      assert.isFalse(existsSync(first?.path ?? ''))
      assert.deepStrictEqual(tally(file), [seen])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('stays as one change moves to Local, and the checkout it works in is never torn down', () =>
    Effect.gen(function* () {
      const file = join(outside(), 'teardown')
      const { task, lead } = yield* taskWith({ copy: [], commands: [], teardown: [tallied(file)] })
      yield* callTool(lead, 'start_change', { name: 'Lane heights' })
      yield* setUpOf(task.taskId)
      const seen = `${realpathSync(task.worktree)} ${composeOf(dirname(task.worktree))}`
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout', 'Lane heights'), { kind: 'moved' })
      const [, heights] = yield* worktreesOf(task.taskId)
      assert.strictEqual(heights?.kind, 'checkout')
      assert.deepStrictEqual(tally(file), [])
      // The task's folder removed: its worktree's teardown runs, and none in the person's checkout.
      yield* finish(task.taskId)
      assert.deepStrictEqual(tally(file), [seen])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('goes as the task’s only worktree moves to Local, and nothing more as the task finishes there', () =>
    Effect.gen(function* () {
      const file = join(outside(), 'teardown')
      const { task } = yield* taskWith({ copy: [], commands: [], teardown: [tallied(file)] })
      const seen = `${realpathSync(task.worktree)} ${composeOf(dirname(task.worktree))}`
      assert.deepStrictEqual(yield* move(task.taskId, 'checkout'), { kind: 'moved' })
      assert.isFalse(existsSync(task.worktree))
      assert.deepStrictEqual(tally(file), [seen])
      yield* finish(task.taskId)
      assert.deepStrictEqual(tally(file), [seen])
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('the stack a task’s worktree names', () => {
  it.live('reaches what runs there, its terminal and its lead, and not a run of the default branch', () =>
    Effect.gen(function* () {
      const notes = outside()
      const { project, task } = yield* taskWith({ copy: [], commands: [] })
      const stack = composeOf(dirname(task.worktree))
      const launches = yield* Launches
      const instance = yield* Instance
      yield* launches.keep({
        projectId: project.projectId,
        run: { command: noted(join(notes, 'run')), setup: null },
        actorId: instance.personId,
      })
      yield* launches.start({ projectId: project.projectId, taskId: task.taskId, threadId: task.threadId })
      yield* until(
        Effect.sync(() => existsSync(join(notes, 'run'))),
        (there) => there,
      )
      assert.strictEqual(readFileSync(join(notes, 'run'), 'utf8'), `${realpathSync(task.worktree)}\n${stack}`)
      // The default branch runs in a copy of its own, under Compose's own name.
      yield* launches.start({ projectId: project.projectId, taskId: null, threadId: null })
      yield* until(
        Effect.sync(() => readFileSync(join(notes, 'run'), 'utf8')),
        (seen) => !seen.startsWith(realpathSync(task.worktree)),
      )
      assert.strictEqual(readFileSync(join(notes, 'run'), 'utf8').split('\n')[1], '')

      const terminal = yield* launches.terminalFolder({ projectId: project.projectId, taskId: task.taskId })
      assert.deepStrictEqual(terminal.env, { [COMPOSE]: stack })
      assert.deepStrictEqual((yield* launches.terminalFolder({ projectId: project.projectId, taskId: null })).env ?? {}, {})

      yield* (yield* Sessions).start({ threadId: task.threadId, agentId: 'codex' })
      assert.strictEqual(lastSession()?.cwd, task.worktree)
      assert.strictEqual(lastSession()?.env[COMPOSE], stack)
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('a teardown a lead records', () => {
  it.live('is kept beside the setup, and the lead is told it runs as each task’s folder goes, its own too', () =>
    Effect.gen(function* () {
      const { path, project, lead } = yield* taskWith(null)
      const told = yield* callTool(lead, 'record_setup', {
        commands: ['docker compose up -d --wait'],
        teardown: [' docker compose down --volumes ', ''],
      })
      assert.strictEqual(
        told,
        `Recorded ${basename(path)}'s setup: Althar gets every later task's folder ready with it before its lead starts. Its teardown runs in each task's folder, this one's too, just before the folder goes.`,
      )
      assert.deepInclude((yield* recordedIn(project.projectId)) ?? {}, {
        commands: ['docker compose up -d --wait'],
        teardown: ['docker compose down --volumes'],
      })
      const [shown] = yield* (yield* Projects).repositories(project.projectId)
      assert.deepStrictEqual(shown?.setup?.teardown, ['docker compose down --volumes'])
    }).pipe(Effect.provide(withCleanup())),
  )

  it.live('is refused where it reaches past this computer, which always asks, and nothing is recorded', () =>
    Effect.gen(function* () {
      const { project, lead, repositoryId } = yield* taskWith(null)
      const before = yield* recordedIn(project.projectId)
      const refused = yield* callTool(lead, 'record_setup', {
        commands: ['make up'],
        teardown: ['cd infra && terraform destroy -auto-approve'],
      })
      assert.match(refused, /^A teardown undoes only what the setup made on this computer/)
      assert.include(refused, 'terraform destroy')
      assert.deepStrictEqual(yield* recordedIn(project.projectId), before)
      // Nor kept from the project's settings.
      const kept = yield* Effect.flip(
        (yield* Projects).setRepository({
          projectId: project.projectId,
          repositoryId,
          setup: { copy: [], commands: [], teardown: ['npm publish'] },
        }),
      )
      assert.deepInclude(kept, { _tag: 'ProjectRefused', reason: 'bad_setup' })
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('a teardown the person keeps in the project’s settings', () => {
  it.live('is tidied and kept, and stays where a window that doesn’t show it saves the setup', () =>
    Effect.gen(function* () {
      const { project, repositoryId } = yield* taskWith({ copy: [], commands: ['make up'], teardown: ['  make down  ', ' '] })
      const projects = yield* Projects
      assert.deepStrictEqual((yield* projects.repositories(project.projectId))[0]?.setup, {
        copy: [],
        commands: ['make up'],
        teardown: ['make down'],
        by: 'person',
      })
      // An older window sends the files and commands alone.
      yield* projects.setRepository({ projectId: project.projectId, repositoryId, setup: { copy: [], commands: ['make start'] } })
      assert.deepInclude((yield* recordedIn(project.projectId)) ?? {}, { commands: ['make start'], teardown: ['make down'] })
      // And one that shows it may empty it.
      yield* projects.setRepository({
        projectId: project.projectId,
        repositoryId,
        setup: { copy: [], commands: ['make start'], teardown: [] },
      })
      assert.deepStrictEqual((yield* projects.repositories(project.projectId))[0]?.setup?.teardown, [])
    }).pipe(Effect.provide(withCleanup())),
  )
})

describe('the stack a task’s folder names', () => {
  it('is its project’s and its task’s, as Compose takes a name', () => {
    assert.strictEqual(composeOf('/Users/ada/Althar/kestrel-api/retry-checkout'), 'kestrel-api-retry-checkout')
    assert.strictEqual(composeOf('C:\\Users\\Ada\\Althar\\Kestrel.API\\retry-checkout\\'), 'kestrel-api-retry-checkout')
    assert.strictEqual(composeOf('/tmp/_scratch/one'), 'scratch-one')
  })
})
