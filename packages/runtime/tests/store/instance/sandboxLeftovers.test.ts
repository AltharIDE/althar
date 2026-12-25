import { execFileSync, spawn, spawnSync } from 'node:child_process'
import {
  chmodSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmdirSync,
  symlinkSync,
  unlinkSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join, relative } from 'node:path'

import { Ids, newId, now } from '@althar/domain'
import { agents, bundledCodex, type SandboxLeaves } from '@althar/provider-adapters'
import { waitFor } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import {
  lookAtPlaces,
  mountPoints,
  type Mounts,
  placesIn,
  placesNow,
  recordPlaces,
  sweepPlaces,
} from '../../../src/store/instance/sandboxLeftovers'
import { Sessions } from '../../../src/sessions/sessions'
import { launches, runtime, SANDBOXED_FILES, task, until } from '../../support/support'

/*
 * What an agent's sandbox leaves in the person's checkout and a task's
 * worktree (DEV-286), and Althar taking it away: written by hand as Claude
 * Code's and Codex's sandboxes leave it when they are killed, the sandbox's
 * mounts said by the test; left by a session's agent and taken away as the
 * session ends; and, where bubblewrap runs, left by Codex's own sandbox
 * killed mid-command.
 */

const linux = process.platform === 'linux'

const env = {
  ...process.env,
  GIT_AUTHOR_NAME: 'Test',
  GIT_AUTHOR_EMAIL: 'test@althar.test',
  GIT_COMMITTER_NAME: 'Test',
  GIT_COMMITTER_EMAIL: 'test@althar.test',
}
const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd, env, encoding: 'utf8' })

/** The person's checkout with one commit, and a task's worktree of it beside it. */
const checkoutAndWorktree = () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-leftovers-'))
  const checkout = join(root, 'checkout')
  mkdirSync(checkout)
  git(checkout, 'init', '-q', '-b', 'main')
  git(checkout, 'config', 'maintenance.auto', 'false')
  writeFileSync(join(checkout, 'README.md'), 'hello\n')
  git(checkout, 'add', '.')
  git(checkout, 'commit', '-q', '-m', 'first')
  const worktree = join(root, 'task')
  git(checkout, 'worktree', 'add', '-q', '-b', 'task', worktree)
  return { checkout, worktree }
}

/** Every path under a folder with its kind, mode and bytes: byte-identical means equal. */
const snapshot = (folder: string): Record<string, string> => {
  const found: Record<string, string> = {}
  const walk = (at: string) => {
    for (const name of readdirSync(at)) {
      const path = join(at, name)
      const stat = lstatSync(path)
      const kind = stat.isDirectory() ? 'dir' : stat.isFile() ? 'file' : 'other'
      found[relative(folder, path)] = `${kind} ${(stat.mode & 0o777).toString(8)} ${kind === 'file' ? readFileSync(path, 'base64') : ''}`
      if (stat.isDirectory()) walk(path)
    }
  }
  walk(folder)
  return found
}
const snapshots = (checkout: string, worktree: string) => ({ checkout: snapshot(checkout), worktree: snapshot(worktree) })

/** What Claude Code's sandbox leaves when killed: an empty read-only file where a path it protects was missing. */
const claudePlaceholder = (path: string) => {
  writeFileSync(path, '')
  chmodSync(path, 0o444)
}

/** What Codex's leaves: an empty folder it mounted a read-only one on. */
const codexPlaceholder = (path: string) => mkdirSync(path)

/** What each agent's entry says its sandbox leaves, and both together, as when both run in one worktree. */
const claude = agents['claude-code'].strategy.sandboxLeaves
const codexLeaves = agents.codex.strategy.sandboxLeaves
const both: SandboxLeaves = { ...claude, ...codexLeaves }

/** Sandboxes mounted on these paths, as /proc would say. */
const mountedOn =
  (...paths: Array<string>): Mounts =>
  async () =>
    new Set(paths)
const nothingMounted = mountedOn()

/** A process of an agent, as the runtime records one before it spawns it; ended or not. */
const agentProcess = (state: 'running' | 'exited' | 'launching', runtimeInstanceId?: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const id = yield* newId(Ids.process)
    yield* sql`INSERT INTO processes ${sql.insert({
      id,
      deviceId: instance.deviceId,
      runtimeInstanceId: runtimeInstanceId ?? instance.id,
      purpose: 'agent',
      executable: 'claude',
      launchedAt: yield* now,
      state,
      // Spawned, as a pid above Linux's pid_max no process here has, so recovering never signals one.
      ...(state === 'launching' ? {} : { pid: 2_147_483_000 }),
    })}`
    return id
  })

const ended = (id: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql`UPDATE processes SET state = 'exited', ended_at = ${new Date().toISOString()} WHERE id = ${id}`,
  )

const recordsLeft = Effect.flatMap(
  SqlClient.SqlClient,
  (sql) => sql<{ path: string; processId: string }>`SELECT path, process_id FROM sandbox_places`,
)

/** An agent that ran in `worktree`, its sandbox mounted on what `run` made while it ran, then ended: what Althar sweeps after. */
const ranAndEnded = (worktree: string, leaves: SandboxLeaves | undefined, run: () => Array<string>) =>
  Effect.gen(function* () {
    const agent = yield* agentProcess('running')
    yield* recordPlaces(agent, [worktree], leaves)
    yield* lookAtPlaces(mountedOn(...run()))
    yield* ended(agent)
    return agent
  })

describe('placesIn', () => {
  it('names the root of a worktree and the git directory it shares with the checkout', () => {
    const { checkout, worktree } = checkoutAndWorktree()
    const places = placesIn(worktree, both).map((place) => place.path)
    for (const name of ['.codex', '.agents', '.aws', '.idea']) assert.include(places, join(worktree, name))
    assert.include(places, join(checkout, '.git', 'config.lock'))
    assert.notInclude(places, join(worktree, '.git'))
  })

  it("names only what the agent's own sandbox makes, in the shape it makes it", () => {
    const { checkout, worktree } = checkoutAndWorktree()
    const ofClaude = placesIn(worktree, claude)
    for (const name of ['.agents', '.aws', '.codex'])
      assert.notInclude(
        ofClaude.map((place) => place.path),
        join(worktree, name),
      )
    assert.deepInclude(ofClaude, { path: join(worktree, '.idea'), shape: 'file' })
    assert.deepInclude(ofClaude, { path: join(checkout, '.git', 'config.lock'), shape: 'file' })
    assert.deepStrictEqual(
      placesIn(worktree, codexLeaves),
      ['.agents', '.aws', '.codex'].map((name) => ({ path: join(worktree, name), shape: 'folder' })),
    )
    // An agent whose sandbox makes nothing, or that has none: nothing to record.
    assert.deepStrictEqual(placesIn(worktree, undefined), [])
  })

  it('is nothing to record off Linux, where no sandbox mounts over a missing path', async () => {
    const { worktree } = checkoutAndWorktree()
    assert.deepStrictEqual(await placesNow([worktree], both, 'darwin'), [])
  })
})

describe.skipIf(!linux)('reading what is mounted', () => {
  const fakeProc = () => {
    const proc = mkdtempSync(join(tmpdir(), 'althar-proc-'))
    const add = (pid: string, space: string, points: Array<string> | 'unreadable') => {
      mkdirSync(join(proc, pid, 'ns'), { recursive: true })
      symlinkSync(space, join(proc, pid, 'ns', 'mnt'))
      // A folder where mountinfo is: read, it fails as a namespace's that is there but can't be read does.
      if (points === 'unreadable') mkdirSync(join(proc, pid, 'mountinfo'))
      else
        writeFileSync(
          join(proc, pid, 'mountinfo'),
          points.map((point, index) => `${index} 1 0:7 / ${point} ro - tmpfs tmpfs ro\n`).join(''),
        )
    }
    mkdirSync(join(proc, 'self'))
    return { proc, add }
  }

  it('reads every mount namespace once, with mountinfo escapes read back', async () => {
    const { proc, add } = fakeProc()
    add('1', 'mnt:[1]', ['/'])
    add('20', 'mnt:[2]', ['/', '/home/me/my\\040repo/.git/config.lock'])
    // The same namespace again: not read twice.
    add('21', 'mnt:[2]', ['/never/read'])
    const points = await mountPoints(proc)
    assert.isTrue(points?.has('/home/me/my repo/.git/config.lock'))
    assert.isFalse(points?.has('/never/read'))
  })

  it("reads a namespace by another of its processes where the first couldn't be read, or had gone", async () => {
    const { proc, add } = fakeProc()
    add('20', 'mnt:[2]', 'unreadable')
    add('21', 'mnt:[2]', ['/home/me/repo/.codex'])
    // Gone as it was read: no mountinfo.
    mkdirSync(join(proc, '30', 'ns'), { recursive: true })
    symlinkSync('mnt:[3]', join(proc, '30', 'ns', 'mnt'))
    add('31', 'mnt:[3]', ['/home/me/repo/.agents'])
    const points = await mountPoints(proc)
    assert.isTrue(points?.has('/home/me/repo/.codex'))
    assert.isTrue(points?.has('/home/me/repo/.agents'))
  })

  it("can't say what is mounted where a namespace that is there can't be read", async () => {
    const { proc, add } = fakeProc()
    add('1', 'mnt:[1]', ['/'])
    add('40', 'mnt:[4]', 'unreadable')
    assert.isUndefined(await mountPoints(proc))
  })
})

describe.skipIf(!linux)('taking away what a sandbox left', () => {
  it.effect('leaves the checkout and the worktree byte-identical after a killed sandbox', () =>
    Effect.gen(function* () {
      const { checkout, worktree } = checkoutAndWorktree()
      const before = snapshots(checkout, worktree)
      // Claude Code's in the shared .git and at the root, Codex's at the root, mounted on while it ran, left when it was killed.
      const files = [join(checkout, '.git', 'config.lock'), join(worktree, '.idea'), join(checkout, '.git', 'branches')]
      const folders = ['.agents', '.aws', '.codex'].map((name) => join(worktree, name))
      yield* ranAndEnded(worktree, both, () => {
        for (const path of files) claudePlaceholder(path)
        for (const path of folders) codexPlaceholder(path)
        return [...files, ...folders]
      })
      assert.notDeepEqual(snapshot(worktree), before.worktree)
      assert.sameMembers([...(yield* sweepPlaces(nothingMounted))], [...files, ...folders])
      assert.deepStrictEqual(snapshots(checkout, worktree), before)
      assert.deepStrictEqual(yield* recordsLeft, [])
    }).pipe(Effect.provide(runtime())),
  )

  it.effect("lets the person's git config work again once a left config.lock is taken away", () =>
    Effect.gen(function* () {
      const { checkout, worktree } = checkoutAndWorktree()
      const lock = join(checkout, '.git', 'config.lock')
      yield* ranAndEnded(worktree, claude, () => {
        claudePlaceholder(lock)
        return [lock]
      })
      const locked = spawnSync('git', ['config', 'user.name', 'Person'], { cwd: checkout, encoding: 'utf8' })
      assert.notStrictEqual(locked.status, 0)
      assert.match(locked.stderr, /could not lock config file/)
      yield* sweepPlaces(nothingMounted)
      git(checkout, 'config', 'user.name', 'Person')
      git(checkout, 'config', '--unset', 'user.name')
    }).pipe(Effect.provide(runtime())),
  )

  it.effect("keeps the person's own .codex, whatever its shape, and keeps a missing one missing", () =>
    Effect.gen(function* () {
      const { worktree } = checkoutAndWorktree()
      const theirs = join(worktree, '.codex')
      // An empty read-only file, as the one in ai-teacher was: there before the sandbox started, so never Althar's to take.
      claudePlaceholder(theirs)
      yield* ranAndEnded(worktree, both, () => [theirs])
      yield* sweepPlaces(nothingMounted)
      assert.isTrue(lstatSync(theirs).isFile())

      const { worktree: other } = checkoutAndWorktree()
      const made = join(other, '.codex')
      yield* ranAndEnded(other, codexLeaves, () => {
        codexPlaceholder(made)
        return [made]
      })
      yield* sweepPlaces(nothingMounted)
      assert.isFalse(existsSync(made))
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('keeps what no sandbox was seen mounted on: what the person made while the agent ran', () =>
    Effect.gen(function* () {
      const { checkout, worktree } = checkoutAndWorktree()
      // Codex idle, its sandbox never mounted: an empty .codex of the person's, and an empty read-only .gitmodules, a place
      // Codex's sandbox never makes and so never recorded for it.
      yield* ranAndEnded(worktree, codexLeaves, () => {
        mkdirSync(join(worktree, '.codex'))
        claudePlaceholder(join(worktree, '.gitmodules'))
        return []
      })
      const made = snapshots(checkout, worktree)
      assert.deepStrictEqual(yield* sweepPlaces(nothingMounted), [])
      assert.deepStrictEqual(snapshots(checkout, worktree), made)
      assert.deepStrictEqual(yield* recordsLeft, [])
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('keeps what took the place of what a sandbox was seen on, what is written into, and what is of another shape', () =>
    Effect.gen(function* () {
      const { checkout, worktree } = checkoutAndWorktree()
      const replaced = join(worktree, '.codex')
      const lock = join(checkout, '.git', 'config.lock')
      const holding = join(worktree, '.aws')
      const otherShape = join(worktree, '.idea')
      yield* ranAndEnded(worktree, both, () => {
        codexPlaceholder(replaced)
        claudePlaceholder(lock)
        codexPlaceholder(holding)
        // A folder where Claude Code's sandbox makes a file: mounted on, but no placeholder of its.
        mkdirSync(otherShape)
        return [replaced, lock, holding, otherShape]
      })
      // Once the sandbox had gone, the person put their own in their place, alike as they look, and wrote into one.
      rmdirSync(replaced)
      mkdirSync(replaced)
      unlinkSync(lock)
      claudePlaceholder(lock)
      writeFileSync(join(holding, 'config'), '[default]\n')
      const made = snapshots(checkout, worktree)
      assert.deepStrictEqual(yield* sweepPlaces(nothingMounted), [])
      assert.deepStrictEqual(snapshots(checkout, worktree), made)
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('keeps a place mounted on to try again, and everything while what is mounted can’t be read', () =>
    Effect.gen(function* () {
      const { worktree } = checkoutAndWorktree()
      const mounted = join(worktree, '.aws')
      const idea = join(worktree, '.idea')
      yield* ranAndEnded(worktree, both, () => {
        codexPlaceholder(mounted)
        claudePlaceholder(idea)
        return [mounted, idea]
      })
      // Another sandbox still mounted on one.
      assert.deepStrictEqual(yield* sweepPlaces(mountedOn(mounted)), [idea])
      assert.deepStrictEqual(
        (yield* recordsLeft).map((row) => row.path),
        [mounted],
      )
      // A namespace that couldn't be read.
      assert.deepStrictEqual(yield* sweepPlaces(async () => undefined), [])
      assert.isTrue(existsSync(mounted))
      assert.deepStrictEqual(yield* sweepPlaces(nothingMounted), [mounted])
      assert.deepStrictEqual(yield* recordsLeft, [])
    }).pipe(Effect.provide(runtime())),
  )
})

describe.skipIf(!linux)('the record of where sandboxes may leave placeholders', () => {
  it.effect('holds a place while any process that recorded it runs, one that found it there already included', () =>
    Effect.gen(function* () {
      const { checkout, worktree } = checkoutAndWorktree()
      const before = snapshot(checkout)
      const lock = join(checkout, '.git', 'config.lock')
      yield* ranAndEnded(worktree, claude, () => {
        claudePlaceholder(lock)
        return [lock]
      })
      // Launched before a sweep took it away: finds it there, and its own sandbox may mount on it as it runs.
      const next = yield* agentProcess('running')
      yield* recordPlaces(next, [worktree], claude)
      assert.deepStrictEqual(yield* sweepPlaces(nothingMounted), [])
      assert.isTrue(existsSync(lock))
      yield* ended(next)
      assert.deepStrictEqual(yield* sweepPlaces(nothingMounted), [lock])
      assert.deepStrictEqual(snapshot(checkout), before)
      assert.deepStrictEqual(yield* recordsLeft, [])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('records a launch only once a sweep under way is done, and the sweep forgets only what it settled', () =>
    Effect.gen(function* () {
      const { worktree } = checkoutAndWorktree()
      const codex = join(worktree, '.codex')
      yield* ranAndEnded(worktree, codexLeaves, () => {
        codexPlaceholder(codex)
        return [codex]
      })
      // The sweep pauses as it reads what is mounted.
      const reading = yield* Deferred.make<void>()
      const go = yield* Deferred.make<void>()
      const sweeping = yield* Effect.forkChild(
        sweepPlaces(async () => {
          Effect.runSync(Deferred.succeed(reading, undefined))
          await Effect.runPromise(Deferred.await(go))
          return new Set<string>()
        }),
      )
      yield* Deferred.await(reading)
      // A launch in the same worktree meanwhile: its record waits for the sweep.
      const launching = yield* agentProcess('launching')
      const recording = yield* Effect.forkChild(recordPlaces(launching, [worktree], codexLeaves))
      // As much as the record reads before it writes, read here after it: had it not waited, it would have written by now.
      yield* Effect.promise(() => placesNow([worktree], codexLeaves))
      yield* Effect.yieldNow
      assert.notInclude(
        (yield* recordsLeft).map((row) => row.processId),
        launching,
      )
      yield* Deferred.succeed(go, undefined)
      assert.deepStrictEqual(yield* Fiber.join(sweeping), [codex])
      yield* Fiber.join(recording)
      // Recorded after the sweep, missing again, and held as its own.
      const left = yield* recordsLeft
      assert.sameMembers(
        left.map((row) => row.path),
        ['.agents', '.aws', '.codex'].map((name) => join(worktree, name)),
      )
      assert.isTrue(left.every((row) => row.processId === launching))
      // Recorded once the sweep had taken `.codex` away: missing, not held as there already.
      const sql = yield* SqlClient.SqlClient
      assert.deepStrictEqual(yield* sql`SELECT DISTINCT missing FROM sandbox_places`, [{ missing: 1 }])
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('keeps what the person makes after a launch that crashed before it spawned anything', () =>
    Effect.gen(function* () {
      const file = join(mkdtempSync(join(tmpdir(), 'althar-profile-')), 'althar.sqlite')
      const { checkout, worktree } = checkoutAndWorktree()
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const instance = yield* Instance
        const crashed = yield* newId(Ids.runtimeInstance)
        yield* sql`INSERT INTO runtime_instances ${sql.insert({ id: crashed, deviceId: instance.deviceId, pid: 4242, appVersion: '0.0.0', startedAt: yield* now })}`
        // Recorded before it was spawned; Althar crashed before it spawned it.
        yield* recordPlaces(yield* agentProcess('launching', crashed), [worktree], both)
      }).pipe(Effect.provide(runtime(file)))
      // Before Althar starts again, the person makes their own: no sandbox ran to make them.
      mkdirSync(join(worktree, '.codex'))
      claudePlaceholder(join(worktree, '.idea'))
      const made = snapshots(checkout, worktree)
      yield* Effect.gen(function* () {
        assert.deepStrictEqual(yield* recordsLeft, [])
      }).pipe(Effect.provide(runtime(file)))
      assert.deepStrictEqual(snapshots(checkout, worktree), made)
    }),
  )

  it.effect("takes away what a crashed launch's sandbox was seen on when Althar starts again, and nothing else", () =>
    Effect.gen(function* () {
      const file = join(mkdtempSync(join(tmpdir(), 'althar-profile-')), 'althar.sqlite')
      const { checkout, worktree } = checkoutAndWorktree()
      const before = snapshot(checkout)
      const lock = join(checkout, '.git', 'config.lock')
      const codex = join(worktree, '.codex')
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const instance = yield* Instance
        const crashed = yield* newId(Ids.runtimeInstance)
        yield* sql`INSERT INTO runtime_instances ${sql.insert({ id: crashed, deviceId: instance.deviceId, pid: 4242, appVersion: '0.0.0', startedAt: yield* now })}`
        // Spawned and running when Althar crashed, its sandbox seen mounted on what it made as Althar last looked.
        yield* recordPlaces(yield* agentProcess('running', crashed), [worktree], both)
        claudePlaceholder(lock)
        codexPlaceholder(codex)
        yield* lookAtPlaces(mountedOn(lock, codex))
      }).pipe(Effect.provide(runtime(file)))
      // The person's own, made after the crash: never seen under a mount.
      mkdirSync(join(worktree, '.agents'))
      yield* Effect.gen(function* () {
        assert.deepStrictEqual(yield* recordsLeft, [])
      }).pipe(Effect.provide(runtime(file)))
      assert.deepStrictEqual(snapshot(checkout), before)
      assert.isFalse(existsSync(codex))
      assert.isTrue(lstatSync(join(worktree, '.agents')).isDirectory())
    }),
  )
})

/*
 * The whole of it as a session runs: the agent's process records its places as
 * it launches, Althar looks at its sandbox's mounts as the session ends, and
 * sweeps once its process has gone, with nothing of it called by the test.
 */
describe.skipIf(!linux)("a session's sandbox", () => {
  /** Where the session's agent was launched, and so where its sandbox may leave its files. */
  const sessionPlaces = () => {
    const cwd = launches.at(-1)?.cwd ?? ''
    return SANDBOXED_FILES.map((name) => join(cwd, name))
  }

  it.live('has what it made taken away once the session is stopped, and what the person made kept', () => {
    // Mounted on while the sandbox runs, which goes with the agent's process.
    const sandbox = { on: new Set<string>(), pid: 0 }
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* task()
      const sessionId = yield* sessions.start({ threadId: created.threadId, agentId: 'process-sandboxed' })
      const [made, theirs] = sessionPlaces()
      if (made === undefined || theirs === undefined) return assert.fail('The session launched nowhere')
      const [agent] = yield* sql<{ pid: number }>`SELECT pid FROM processes WHERE provider_session_id = ${sessionId} AND purpose = 'agent'`
      sandbox.pid = agent?.pid ?? 0
      claudePlaceholder(made)
      sandbox.on.add(made)
      // Alike, but no sandbox mounted on it.
      claudePlaceholder(theirs)
      yield* sessions.stop(created.threadId)
      yield* until(recordsLeft, (rows) => rows.length === 0)
      assert.isFalse(existsSync(made))
      assert.isTrue(existsSync(theirs))
    }).pipe(Effect.provide(runtime(':memory:', {}, { sandboxMounts: async () => (alive(sandbox.pid) ? new Set(sandbox.on) : new Set()) })))
  })

  it.live('has what it left taken away once its agent has gone on its own, its sandbox still mounted as that is seen', () => {
    // Still mounted at the first look, as the agent's end is seen; gone by the sweep after.
    const sandbox = { on: new Set<string>(), looks: 0 }
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* task()
      const sessionId = yield* sessions.start({ threadId: created.threadId, agentId: 'process-sandboxed' })
      const [made] = sessionPlaces()
      if (made === undefined) return assert.fail('The session launched nowhere')
      claudePlaceholder(made)
      sandbox.on.add(made)
      const [agent] = yield* sql<{ pid: number }>`SELECT pid FROM processes WHERE provider_session_id = ${sessionId} AND purpose = 'agent'`
      process.kill(agent?.pid ?? 0, 'SIGKILL')
      yield* until(recordsLeft, (rows) => rows.length === 0)
      assert.isFalse(existsSync(made))
      assert.isAtLeast(sandbox.looks, 2)
    }).pipe(
      Effect.provide(
        runtime(
          ':memory:',
          {},
          {
            sandboxMounts: async () => {
              sandbox.looks += 1
              return sandbox.looks === 1 ? new Set(sandbox.on) : new Set()
            },
          },
        ),
      ),
    )
  })
})

/** Whether a process still runs. */
function alive(pid: number) {
  try {
    process.kill(pid, 0)
    return pid > 0
  } catch {
    return false
  }
}

/** Whether bubblewrap starts a namespace here: not in a container or a sandbox that forbids nesting one. */
const bubblewrapStarts = () =>
  linux && spawnSync('bwrap', ['--ro-bind', '/', '/', '--dev', '/dev', '--unshare-user', '--unshare-net', 'true']).status === 0

const codex = bundledCodex()

/*
 * Codex's own sandbox, killed mid-command as a stopped lead's can be: it leaves
 * its folders, Althar sees them under its mounts and takes them away, and Codex
 * starts in the worktree after.
 */
describe.skipIf(!bubblewrapStarts() || codex === null)("Codex's sandbox, killed", () => {
  const sandboxed = (worktree: string, home: string, command: Array<string>) =>
    spawn(codex ?? 'codex', ['sandbox', '-P', ':workspace', '-C', worktree, '--', ...command], {
      cwd: worktree,
      env: { ...process.env, CODEX_HOME: home, HOME: home },
      stdio: 'ignore',
      detached: true,
    })

  it.live('leaves the worktree byte-identical once Althar has swept, and Codex starts there after', () =>
    Effect.gen(function* () {
      const { checkout, worktree } = checkoutAndWorktree()
      const home = mkdtempSync(join(tmpdir(), 'althar-codex-home-'))
      const before = snapshots(checkout, worktree)
      const agent = yield* agentProcess('running')
      yield* recordPlaces(agent, [worktree], codexLeaves)

      // Killed as a whole, as a lead that won't stop in its grace period is: no sandbox of it is left to take its folders away.
      const running = sandboxed(worktree, home, ['sleep', '30'])
      yield* Effect.promise(() =>
        waitFor(() => existsSync(join(worktree, '.codex')), Boolean, "Codex's sandbox mounted its protected folders"),
      )
      // Mounted on while it runs, as /proc says: seen, and none of them taken away.
      yield* lookAtPlaces()
      yield* ended(agent)
      assert.deepStrictEqual(yield* sweepPlaces(), [])
      process.kill(-(running.pid ?? 0), 'SIGKILL')
      yield* Effect.promise(() => new Promise((done) => running.once('exit', done)))
      // Its namespace goes once the last process in it has: until then its folders are still mounted on.
      yield* Effect.promise(() =>
        waitFor(
          () => mountPoints(),
          (mounts) => mounts !== undefined && !mounts.has(join(worktree, '.codex')),
          "Codex's sandbox gone",
        ),
      )
      for (const name of ['.agents', '.aws', '.codex']) assert.isTrue(existsSync(join(worktree, name)), `Codex left ${name}`)

      assert.sameMembers(
        [...(yield* sweepPlaces())],
        ['.agents', '.aws', '.codex'].map((name) => join(worktree, name)),
      )
      assert.deepStrictEqual(snapshots(checkout, worktree), before)

      const started = sandboxed(worktree, home, ['true'])
      const code = yield* Effect.promise(() => new Promise((done) => started.once('exit', done)))
      assert.strictEqual(code, 0)
      assert.isFalse(existsSync(join(worktree, '.codex')))
    }).pipe(Effect.provide(runtime())),
  )
})
