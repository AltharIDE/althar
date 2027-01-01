import { randomBytes } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { Api, clientProtocol, emitterPort } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Context, Duration, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'

import { connection, services } from '../../src/api/api'
import { listenDue } from '../../src/workflow/changes/changeRecords'
import { Coordinator } from '../../src/coordinator/coordinator'
import { makeFollowing } from '../../src/workflow/pullRequests/follow'
import { hasBranch, Projects, towardHere, towardIn } from '../../src/workspace/projects/projects'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import { timestamp } from '../../src/store/records/records'
import type { RuntimeOptions } from '../../src/store/instance/config'
import { listWorktrees, lookAt } from '../../src/workspace/elsewhere/look'
import { placesOf, within } from '../../src/workspace/elsewhere/places'
import { describeWorktree } from '../../src/workflow/tasks/elsewhere'
import { Folders } from '../../src/workspace/projects/folders'
import { Secrets } from '../../src/connections/secrets'

import { connect, runtimeWith } from '../support/changesSupport'
import { computer, sessionIds } from '../support/elsewhereFixtures'
import { fakeAgents, fakeConnectors, HOST, hosted, repository, ROOMY, runtime } from '../support/support'

/*
 * The rarer paths of the API, projects, following and what other tools left, as the window meets them: a thing that isn't
 * there any more, a workspace that takes no workers, an editor that isn't set up, a project with nothing bound to it.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

const connected = (options: { readonly workers?: RuntimeOptions['workers']; readonly editors?: RuntimeOptions['editors'] } = {}) =>
  Effect.gen(function* () {
    const context = yield* Layer.build(
      services({
        database: ':memory:',
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: fakeAgents(),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        busy: { machine: ROOMY },
        checksAppear: Duration.zero,
        ...(options.workers === undefined ? {} : { workers: options.workers }),
        ...(options.editors === undefined ? {} : { editors: options.editors }),
      }),
    )
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    yield* Effect.forkScoped(
      Layer.launch(
        connection(
          emitterPort(channel.port1, (data) => data),
          { kind: 'window' },
        ),
      ).pipe(Effect.provideContext(context)),
    )
    const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
    const client = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
    const grant = (path: string) => Context.get(context, Folders).allow(path)
    return { client, grant, context }
  })

const opened = Effect.gen(function* () {
  const made = yield* connected()
  const project = yield* made.client.OpenProject({ commandId: commandId(), grant: yield* made.grant(repository()) })
  return { ...made, project }
})

const OTHER = 'wrk_' + 'f'.repeat(32)
const GONE = 'proj_' + '9'.repeat(32)

describe('what the API says of things that are not there', () => {
  it.live('refuses a tracker, containers and a host reach for a project or connection it hasn’t', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, project } = yield* opened
        const noProject = yield* Effect.flip(client.GetProjectTracker({ projectId: GONE }))
        assert.strictEqual(noProject.reason, 'NotFound')
        assert.isNull(yield* client.GetProjectTracker({ projectId: project.id }))
        const noRules = yield* Effect.flip(client.SetProjectRules({ commandId: commandId(), projectId: GONE, pushCommits: false }))
        assert.deepInclude(noRules, { reason: 'NotFound', code: { _tag: 'NotFound', what: 'project' } })
        const noContainers = yield* Effect.flip(client.ListContainers({ connectionId: 'conn_none' }))
        assert.strictEqual(noContainers.reason, 'NotFound')
        const noReach = yield* Effect.flip(client.ReadHostReach({ connectionId: 'conn_none' }))
        assert.isString(noReach.message)
        const noOwners = yield* Effect.flip(client.ListRepositoryOwners({ connectionId: 'conn_none' }))
        assert.isString(noOwners.message)
      }),
    ),
  )

  it.live('says a task that is gone can’t be trusted a bot, merged when green, or left in the merge line', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* opened
        const trust = yield* Effect.flip(client.TrustBot({ commandId: commandId(), taskId: 'task_gone', login: 'robot[bot]' }))
        assert.strictEqual(trust.reason, 'NotFound')
        const green = yield* Effect.flip(
          client.MergeWhenGreen({
            commandId: commandId(),
            taskId: 'task_gone',
            url: 'https://x.test/pull/1',
            head: 'abc',
            press: 'press_1',
          }),
        )
        assert.strictEqual(green.message, 'That task is gone.')
        // Leaving a line it was never in asks nothing of a task that isn't there.
        yield* client.LeaveMergeLine({ commandId: commandId(), taskId: 'task_gone', url: 'https://x.test/pull/1', press: 'press_1' })
      }),
    ),
  )

  it.live('refuses to merge past the queue with a way of merging named, before looking at the task', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* opened
        const refused = yield* Effect.flip(
          client.Merge({
            commandId: commandId(),
            taskId: 'task_gone',
            url: 'https://x.test/pull/1',
            head: 'abc',
            how: 'review',
            bypassQueue: true,
          }),
        )
        assert.strictEqual(refused.message, 'Ship the waiting commits before merging without the queue.')
      }),
    ),
  )

  it.live('says a card’s issue answer to a thread that isn’t there is not found', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* opened
        const refused = yield* Effect.flip(client.PreferIssueCards({ commandId: commandId(), threadId: 'thread_gone', atOnce: true }))
        assert.strictEqual(refused.reason, 'NotFound')
      }),
    ),
  )
})

describe('workers a workspace takes none of', () => {
  it.live('says so to updating, cancelling an update, adding, a code and choosing projects', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected()
        const worker = 'wrk_' + '1'.repeat(32)
        const reasons = [
          yield* Effect.flip(client.UpdateWorker({ commandId: commandId(), workerId: worker })),
          yield* Effect.flip(client.CancelWorkerUpdate({ commandId: commandId(), workerId: worker })),
          yield* Effect.flip(client.AddWorker({ commandId: commandId(), publicKey: 'S0VZ', name: 'box' })),
          yield* Effect.flip(client.CreateWorkerCode({ name: 'box' })),
          yield* Effect.flip(client.SetWorkerProjects({ commandId: commandId(), workerId: worker, projectIds: [] })),
        ].map((refused) => refused.reason)
        assert.deepStrictEqual(reasons, ['WorkersOff', 'WorkersOff', 'WorkersOff', 'WorkersOff', 'WorkersOff'])
      }),
    ),
  )

  it.live('updates a worker as its home does, and says why it couldn’t be, and leaves a project list empty as given', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const worker = 'wrk_' + '2'.repeat(32)
        const calls: Array<string> = []
        const { client } = yield* connected({
          workers: {
            list: () => [],
            enrolled: () => [],
            open: () => Effect.die('No worker'),
            update: (id) => (id === worker ? Effect.sync(() => void calls.push(`update ${id}`)) : Effect.fail('It is busy.')),
            cancelUpdate: (id) => (id === worker ? Effect.sync(() => void calls.push(`cancel ${id}`)) : Effect.fail('It isn’t updating.')),
            adds: () => true,
            admin: {
              add: () => Effect.fail('That key is taken.'),
              code: () => Effect.fail('No more codes.'),
              assign: (id, projectIds) =>
                projectIds.length === 0 ? Effect.sync(() => void calls.push(`assign ${id}`)) : Effect.fail('Not that one.'),
            },
          },
        })
        yield* client.UpdateWorker({ commandId: commandId(), workerId: worker })
        yield* client.CancelWorkerUpdate({ commandId: commandId(), workerId: worker })
        const busy = yield* Effect.flip(client.UpdateWorker({ commandId: commandId(), workerId: OTHER }))
        assert.deepStrictEqual([busy.reason, busy.message], ['WorkerNotUpdated', 'It is busy.'])
        const idle = yield* Effect.flip(client.CancelWorkerUpdate({ commandId: commandId(), workerId: OTHER }))
        assert.deepStrictEqual([idle.reason, idle.message], ['WorkerNotUpdated', 'It isn’t updating.'])
        const added = yield* Effect.flip(client.AddWorker({ commandId: commandId(), publicKey: 'S0VZ', name: ' box ', ssh: '  ' }))
        assert.deepStrictEqual([added.reason, added.message], ['WorkerNotAdded', 'That key is taken.'])
        const code = yield* Effect.flip(client.CreateWorkerCode({ name: 'box' }))
        assert.deepStrictEqual([code.reason, code.message], ['WorkerNotAdded', 'No more codes.'])
        yield* client.SetWorkerProjects({ commandId: commandId(), workerId: worker, projectIds: [] })
        assert.deepStrictEqual(calls, [`update ${worker}`, `cancel ${worker}`, `assign ${worker}`])
      }),
    ),
  )

  it.live('lists a project’s workers as they are, with what the files need only where a worker has checked itself', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, project } = yield* (function* () {
          return yield* Effect.gen(function* () {
            const made = yield* connected({ workers: { list: () => [], enrolled: () => [], open: () => Effect.die('No worker') } })
            const project = yield* made.client.OpenProject({ commandId: commandId(), grant: yield* made.grant(repository()) })
            return { ...made, project }
          })
        })()
        assert.deepStrictEqual(yield* client.ListProjectWorkers({ projectId: project.id }), [])
        const { client: plain, project: plainProject } = yield* opened
        assert.deepStrictEqual(yield* plain.ListProjectWorkers({ projectId: plainProject.id }), [])
      }),
    ),
  )
})

describe('an editor and a storage reading a workspace hasn’t set up', () => {
  it.live('opens no file where the workspace has no editor, and reads a storage size as failed where it measures none', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, project } = yield* opened
        const { threadId } = yield* client.GetCoordinator({ projectId: project.id })
        assert.isFalse(yield* client.OpenCode({ commandId: commandId(), threadId, editor: 'zed', path: 'README.md' }))
        assert.deepStrictEqual(yield* client.GetStorageSize({ place: 'worktrees', refresh: false }), { state: 'failed' })
      }),
    ),
  )

  it.live('opens the coordinator’s file in the checkout, the folder alone where it isn’t there, and nothing outside the folder', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const opens: Array<[string, string, string | null, number | null]> = []
        const { client, grant } = yield* connected({
          editors: {
            list: () => [{ id: 'zed', name: 'Zed' }],
            open: (editor, folder, file, line) => Effect.sync(() => void opens.push([editor, folder, file, line])).pipe(Effect.as(true)),
          },
        })
        const root = repository()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(root) })
        const { threadId } = yield* client.GetCoordinator({ projectId: project.id })
        assert.isTrue(yield* client.OpenCode({ commandId: commandId(), threadId, editor: 'zed', path: 'README.md', line: 3 }))
        assert.isTrue(yield* client.OpenCode({ commandId: commandId(), threadId, editor: 'zed', path: 'missing.md', line: 4 }))
        assert.isFalse(yield* client.OpenCode({ commandId: commandId(), threadId, editor: 'zed', path: '../outside.md' }))
        assert.deepStrictEqual(
          opens.map(([editor, , file, line]) => [editor, file === null ? null : file.endsWith('README.md'), line]),
          [
            ['zed', true, 3],
            ['zed', null, null],
          ],
        )
      }),
    ),
  )
})

describe('starting a task where a worker is asked for', () => {
  it.live('refuses an automatic or named worker the workspace hasn’t, and an aside on one', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, project } = yield* opened
        const steps = [{ key: 'implement' as const, agentId: 'codex', model: null, skipped: false }]
        const auto = yield* Effect.flip(
          client.StartTask({
            commandId: commandId(),
            projectId: project.id,
            title: 'Automatic',
            description: '[lead:finish]',
            steps,
            workerId: 'auto',
          }),
        )
        assert.strictEqual(auto.reason, 'Invalid')
        const named = yield* Effect.flip(
          client.StartTask({
            commandId: commandId(),
            projectId: project.id,
            title: 'Named',
            description: '[lead:finish]',
            steps,
            workerId: OTHER,
          }),
        )
        assert.strictEqual(named.reason, 'Invalid')
        assert.notStrictEqual(auto.message, named.message)
      }),
    ),
  )
})

const HEAD = 'a1b2c3d4e5f60718293a4b5c6d7e8f9012345678'

/** A project in a repository on the fake host, with its coordinator's thread. */
const followed = (github: FakeService) =>
  Effect.gen(function* () {
    const { working } = hosted()
    yield* connect('github', HOST)
    const opened = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const projectId = opened.projectId as ProjectId
    const threadId = yield* (yield* Coordinator).thread(projectId)
    return { projectId, threadId, github }
  })

/** The runtime's own turns slowed to an hour, so the follower here is the only one: a test ticks it by hand. */
const quiet = (github: FakeService) => runtimeWith({ github }, ':memory:', Duration.hours(1))
const follower = () => makeFollowing({ every: Duration.millis(1), due: listenDue })
const pause = Effect.sleep(Duration.millis(5))

const heard = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const rows = yield* sql<{ payload: string }>`SELECT payload FROM record_events WHERE type = 'followed_pull.news' ORDER BY sequence`
  return rows.map((row) => JSON.parse(row.payload) as Record<string, unknown>)
})

const pullRows = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  return yield* sql<{ number: number; state: string; headSha: string | null; checksOutcome: string | null; fromFork: number }>`
    SELECT number, state, head_sha, checks_outcome, from_fork FROM followed_pulls ORDER BY number`
})

/** An errand that waits on a target, as the person asked in their words. */
const errandOn = (projectId: string, threadId: string, target: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const accepted = yield* (yield* Sessions).send({
      envelope: yield* Runtime.envelope('thread.send', {}),
      threadId,
      body: `Merge ${target} once it is green`,
      sender: { kind: 'window' },
      origin: 'system',
    })
    const id = 'errand_edges'
    const at = yield* timestamp
    yield* sql`INSERT INTO errands ${sql.insert({
      id,
      projectId,
      threadId,
      messageId: accepted.inputId,
      words: `Merge ${target} once it is green`,
      state: 'open',
      createdAt: at,
      newsAt: at,
    })}`
    yield* sql`INSERT INTO errand_steps ${sql.insert({
      errandId: id,
      projectId,
      stepKey: 'merge',
      position: 1,
      tool: 'merge_pull_request',
      target,
      request: '{}',
      waits: JSON.stringify([{ kind: 'checks', target }, { kind: 'other' }]),
      state: 'waiting',
    })}`
    return id
  })

const stranger = (github: FakeService, title: string, more: { readonly fork?: ReadonlyArray<string>; readonly headSha?: string } = {}) =>
  github.addPullRequest({ path: ['meridian', 'api'], title, author: 'stranger', member: false, headSha: HEAD, ...more })

describe('following pull requests that move on the host', () => {
  it.live('says one closed unmerged, takes it as open again when reopened, and follows its head as it is pushed', () => {
    const github = makeFakeService({ checksFor: () => [{ name: 'build', state: 'passed' }] })
    github.addRepository(['meridian', 'api'])
    const pull = stranger(github, 'Edge', { fork: ['stranger', 'api'] })
    return Effect.gen(function* () {
      yield* followed(github)
      yield* follower().tick
      assert.deepStrictEqual(
        (yield* pullRows).map((row) => [row.number, row.state, row.headSha, row.fromFork]),
        [[pull.number, 'open', HEAD, 1]],
      )
      github.close(pull.number)
      yield* follower().tick
      assert.deepStrictEqual(
        (yield* heard).map((one) => [one['kind'], one['fromFork']]),
        [['closed', true]],
      )
      assert.strictEqual((yield* pullRows)[0]?.state, 'closed')
      github.reopen(pull.number)
      yield* follower().tick
      assert.strictEqual((yield* pullRows)[0]?.state, 'open')
      const before = (yield* pullRows)[0]?.headSha
      github.pushByHand(pull.number)
      yield* follower().tick
      assert.notStrictEqual((yield* pullRows)[0]?.headSha, before)
    }).pipe(Effect.provide(quiet(github)))
  })

  it.live('reads checks it is forbidden to read as none, and keeps a run going as running until it ends', () => {
    let state: 'running' | 'passed' = 'running'
    const github = makeFakeService({ checksFor: (number) => (number === 3 ? [{ name: 'build', state }] : undefined) })
    github.addRepository(['meridian', 'api'])
    for (const [at, title] of ['Forbidden', 'Missing', 'Running'].entries()) stranger(github, title, { headSha: `${at + 1}`.repeat(40) })
    return Effect.gen(function* () {
      yield* followed(github)
      github.failNext('checks', 'forbidden', undefined, undefined, { after: 0 })
      yield* follower().tick
      const outcomes = () => Effect.map(pullRows, (rows) => rows.map((row) => row.checksOutcome))
      assert.deepStrictEqual(yield* outcomes(), [null, null, 'running'])
      // Running, and still running at the next read: nothing new to say.
      yield* pause
      yield* follower().tick
      assert.deepStrictEqual(yield* outcomes(), [null, null, 'running'])
      assert.deepStrictEqual(yield* heard, [])
      state = 'passed'
      yield* pause
      yield* follower().tick
      assert.strictEqual((yield* pullRows)[2]?.checksOutcome, 'passed')
    }).pipe(Effect.provide(quiet(github)))
  })

  it.live('reads a pull request an errand waits on as its own, and tells it of one the host now says is merged', () => {
    const github = makeFakeService({ checksFor: () => [{ name: 'build', state: 'passed' }] })
    github.addRepository(['meridian', 'api'])
    const pull = stranger(github, 'Awaited')
    const hostile = new Proxy(github, {
      get: (target, key, receiver) =>
        key === 'change'
          ? (...args: Parameters<FakeService['change']>) =>
              Effect.map(target.change(...args), (read) => ({ ...read, state: 'merged' as const, headSha: 'c'.repeat(40) }))
          : Reflect.get(target, key, receiver),
      ownKeys: (target) => Reflect.ownKeys(target),
    })
    return Effect.gen(function* () {
      const { projectId, threadId } = yield* followed(github)
      yield* errandOn(projectId, threadId, `meridian/api#${pull.number}`)
      yield* follower().tick
      yield* pause
      yield* follower().tick
      const rows = yield* pullRows
      assert.strictEqual(rows[0]?.state, 'merged')
      assert.strictEqual(rows[0]?.headSha, 'c'.repeat(40))
      assert.include(
        (yield* heard).map((one) => one['kind']),
        'merged',
      )
    }).pipe(Effect.provide(quiet(hostile as FakeService)))
  })
})

const gitIn = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd, encoding: 'utf8' }).trim()

const emptyHome = () => realpathSync(mkdtempSync(join(tmpdir(), 'althar-edge-home-')))
const aFolder = (name: string) => join(realpathSync(mkdtempSync(join(tmpdir(), 'althar-edge-'))), name)

/** A repository with a remote it has pushed main to, and one worktree of each kind another tool or a person leaves. */
const withWorktrees = () => {
  const root = repository()
  const remote = aFolder('remote.git')
  execFileSync('git', ['init', '-q', '--bare', remote])
  gitIn(root, 'remote', 'add', 'origin', remote)
  gitIn(root, 'push', '-q', '-u', 'origin', 'main')
  gitIn(root, 'fetch', '-q', 'origin')
  const worktree = (name: string, ...rest: Array<string>) => {
    const path = aFolder(name)
    gitIn(root, 'worktree', 'add', '-q', ...rest.map((one) => (one === '<path>' ? path : one)))
    return path
  }
  // Past its upstream: pushed, then one more commit.
  const tracked = worktree('tracked', '-b', 'feature/tracked', '<path>', 'main')
  gitIn(tracked, 'push', '-q', '-u', 'origin', 'feature/tracked')
  writeFileSync(join(tracked, 'more.txt'), 'more\n')
  gitIn(tracked, 'add', '.')
  gitIn(tracked, 'commit', '-q', '-m', 'More')
  // A branch no remote has, a commit ahead of main, and a renamed file not committed.
  const local = worktree('local', '-b', 'feature/local', '<path>', 'main')
  writeFileSync(join(local, 'local.txt'), 'local\n')
  gitIn(local, 'add', '.')
  gitIn(local, 'commit', '-q', '-m', 'Local')
  gitIn(local, 'mv', 'README.md', 'READ.md')
  writeFileSync(join(local, 'new.txt'), 'new\n')
  // Detached, as Codex makes them, and marked as its.
  const detached = worktree('detached', '--detach', '<path>', 'main')
  const dotGit = /gitdir:\s*(.+)/.exec(readFileSync(join(detached, '.git'), 'utf8'))?.[1]?.trim() ?? ''
  writeFileSync(join(dotGit, 'codex-thread.json'), '{}')
  // Locked, and one whose folder is gone.
  const locked = worktree('locked', '-b', 'feature/locked', '<path>', 'main')
  gitIn(root, 'worktree', 'lock', locked)
  const gone = worktree('gone', '-b', 'feature/gone', '<path>', 'main')
  execFileSync('rm', ['-rf', gone])
  return { root, remote, tracked, local, detached, locked, gone }
}

describe('worktrees other tools left, as git lists them', () => {
  it.live('says what each holds against its upstream and its default branch, and leaves out a gone folder, the checkout and Althar’s', () =>
    Effect.gen(function* () {
      const found = withWorktrees()
      const ours = aFolder('ours')
      gitIn(found.root, 'worktree', 'add', '-q', '-b', 'althar/ours', ours, 'main')
      const seen = yield* lookAt(
        [{ bindingId: 'b', name: 'meridian', path: found.root, defaultBranch: 'main' }],
        placesOf(emptyHome(), {}, 'linux'),
        {
          ours: (path) => within(path, ours),
          sessions: new Set(),
        },
      )
      const by = (path: string) => seen.worktrees.find((one) => one.path === realpathSync(path))
      assert.sameMembers(
        seen.worktrees.map((one) => one.path),
        [found.tracked, found.local, found.detached, found.locked].map((path) => realpathSync(path)),
      )
      // One more commit than its upstream, and than the default branch.
      assert.deepInclude(by(found.tracked), {
        unpushed: 1,
        ahead: 1,
        uncommitted: 0,
        branch: 'feature/tracked',
        locked: false,
        tool: 'hand',
      })
      // No upstream: past every remote; a rename counts once, with the new file.
      assert.deepInclude(by(found.local), { unpushed: 1, ahead: 1, uncommitted: 2, branch: 'feature/local' })
      // Detached: no branch, its last commit's time read from git, and Codex's marker says whose.
      assert.deepInclude(by(found.detached), { branch: null, tool: 'codex', unpushed: 0, ahead: 0 })
      // Codex names its folder after the repository, in one of its own: the parent's name says which.
      assert.strictEqual(by(found.detached)?.name, basename(dirname(realpathSync(found.detached))))
      assert.isNotNull(by(found.detached)?.lastAt)
      assert.isTrue(by(found.locked)?.locked)
    }),
  )

  it.live('says nothing of what is past a remote where there is none, nor past a default branch where it has none', () =>
    Effect.gen(function* () {
      const root = repository()
      const plain = aFolder('plain')
      gitIn(root, 'worktree', 'add', '-q', '-b', 'feature/plain', plain, 'main')
      for (const defaultBranch of [null, 'main'] as const) {
        const seen = yield* lookAt([{ bindingId: 'b', name: 'meridian', path: root, defaultBranch }], placesOf(emptyHome(), {}, 'linux'), {
          ours: () => false,
          sessions: new Set(),
        })
        assert.deepStrictEqual(
          seen.worktrees.map((one) => [one.branch, one.unpushed, one.ahead]),
          [['feature/plain', null, defaultBranch === null ? null : 0]],
        )
      }
      // A branch that is its default is the checkout's own work, not another tool's.
      const same = yield* lookAt(
        [{ bindingId: 'b', name: 'meridian', path: root, defaultBranch: 'feature/plain' }],
        placesOf(emptyHome(), {}, 'linux'),
        {
          ours: () => false,
          sessions: new Set(),
        },
      )
      assert.deepStrictEqual(same.worktrees, [])
    }),
  )

  it.live('finds nothing in a folder that is no repository, and lists the worktrees of one without its first', () =>
    Effect.gen(function* () {
      const nowhere = aFolder('nowhere')
      const seen = yield* lookAt(
        [{ bindingId: 'b', name: 'none', path: nowhere, defaultBranch: 'main' }],
        placesOf(emptyHome(), {}, 'linux'),
        {
          ours: () => false,
          sessions: new Set(),
        },
      )
      assert.deepStrictEqual(seen, { worktrees: [], setups: [], conversations: [] })
      const found = withWorktrees()
      const listed = yield* listWorktrees(found.root)
      assert.sameMembers(
        listed
          .map((one) => [realpathSync(one.path), one.branch, one.locked] as const)
          .map(([path, branch, locked]) => `${path}|${branch}|${locked}`),
        [
          [found.tracked, 'feature/tracked', false],
          [found.local, 'feature/local', false],
          [found.detached, null, false],
          [found.locked, 'feature/locked', true],
        ].map(([path, branch, locked]) => `${realpathSync(path as string)}|${branch}|${locked}`),
      )
    }),
  )
})

describe('the branch a project works toward', () => {
  it.live('has a branch only where the name is one git allows and a remote, here or last fetched has it', () =>
    Effect.gen(function* () {
      const root = repository()
      const remote = aFolder('remote.git')
      execFileSync('git', ['init', '-q', '--bare', remote])
      gitIn(root, 'remote', 'add', 'origin', remote)
      gitIn(root, 'push', '-q', 'origin', 'main')
      gitIn(root, 'branch', 'release/1')
      gitIn(root, 'push', '-q', 'origin', 'release/1')
      gitIn(root, 'branch', '-q', '-D', 'release/1')
      gitIn(root, 'branch', 'local-only')
      // A name git refuses.
      assert.isFalse(yield* hasBranch(root, 'bad..name'))
      // Fetched from the remote now, though this clone never had it.
      assert.isTrue(yield* hasBranch(root, 'release/1'))
      // Nowhere at all.
      assert.isFalse(yield* hasBranch(root, 'release/2'))
      // The remote can't be reached: a branch here is still one, and so is one it was last fetched with.
      gitIn(root, 'remote', 'set-url', 'origin', aFolder('gone.git'))
      assert.isTrue(yield* hasBranch(root, 'local-only'))
      assert.isTrue(yield* hasBranch(root, 'release/1'))
      assert.isFalse(yield* hasBranch(root, 'release/3'))
      // Here as a branch of its own, made from the remote's where it has none, and left as it is where it has one.
      yield* towardHere(root, 'release/1')
      assert.strictEqual(gitIn(root, 'rev-parse', 'release/1'), gitIn(root, 'rev-parse', 'origin/release/1'))
      const tip = gitIn(root, 'rev-parse', 'local-only')
      yield* towardHere(root, 'local-only')
      assert.strictEqual(gitIn(root, 'rev-parse', 'local-only'), tip)
    }),
  )

  it.live('works toward the default branch as none, a branch of its own as itself, and nothing as the project’s own', () =>
    Effect.gen(function* () {
      const root = repository()
      const binding = { repository: root, base: 'main', changeTarget: null, workToward: 'release/1' }
      assert.isNull(yield* towardIn(binding, 'main'))
      assert.isNull(yield* towardIn(binding, ''))
      assert.strictEqual(yield* towardIn(binding), 'release/1')
      assert.strictEqual(yield* towardIn(binding, 'release/2'), 'release/2')
      // A folder that is no repository: the default branch it was bound with.
      assert.isNull(yield* towardIn({ ...binding, repository: aFolder('none'), base: null, workToward: 'main' }))
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a project’s repositories', () => {
  it.live('keeps its last repository, and reads one with no clone on this computer by what it was added with', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const sql = yield* SqlClient.SqlClient
      const root = repository()
      gitIn(root, 'remote', 'add', 'origin', 'git@github.com:meridian/app.git')
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', { path: root }), path: root })
      const [bound] = yield* projects.repositories(opened.projectId)
      assert.strictEqual(bound?.remote, 'git@github.com:meridian/app.git')
      const refused = yield* Effect.flip(projects.leaveOut(opened.projectId, bound?.id ?? ''))
      assert.deepInclude(refused, { _tag: 'ProjectRefused', reason: 'last_repository' })
      // Its clone isn't on this computer: nothing of git is read, and its added remote is what it says.
      yield* sql`DELETE FROM repository_locations WHERE project_id = ${opened.projectId}`
      const [away] = yield* projects.repositories(opened.projectId)
      assert.deepInclude(away, { path: null, branch: null, fork: null })
      assert.strictEqual(away?.remote, 'git@github.com:meridian/app.git')
      assert.deepStrictEqual(away?.branches, ['main'])
      const parent = yield* Effect.flip(projects.addParentRemote(opened.projectId, away?.id ?? ''))
      assert.deepInclude(parent, { _tag: 'ProjectRefused', reason: 'not_a_fork' })
      const toward = yield* Effect.flip(
        projects.setRepository({ projectId: opened.projectId, repositoryId: away?.id ?? '', workToward: 'release/1' }),
      )
      assert.strictEqual(toward._tag, 'BranchNotFound')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says a repository that is not a fork has no parent to add, and works toward the default branch as nothing', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const root = repository()
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', { path: root }), path: root })
      const [bound] = yield* projects.repositories(opened.projectId)
      const refused = yield* Effect.flip(projects.addParentRemote(opened.projectId, bound?.id ?? ''))
      assert.deepInclude(refused, { _tag: 'ProjectRefused', reason: 'not_a_fork' })
      // Toward the branch it already goes to changes nothing; so does being asked again.
      yield* projects.setRepository({ projectId: opened.projectId, repositoryId: bound?.id ?? '', workToward: 'main' })
      assert.isNull((yield* projects.repositories(opened.projectId))[0]?.workToward)
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Toward main' }),
        projectId: opened.projectId,
        title: 'Toward main',
        draft: true,
        toward: 'main',
      })
      assert.isString(task.taskId)
      const missing = yield* Effect.flip(
        projects.createTask({
          envelope: yield* Runtime.envelope('task.create', { title: 'Toward nowhere' }),
          projectId: opened.projectId,
          title: 'Toward nowhere',
          draft: true,
          toward: 'release/9',
        }),
      )
      assert.strictEqual(missing._tag, 'BranchNotFound')
    }).pipe(Effect.provide(runtime())),
  )
})

/** A window on a runtime whose workspace has what other tools left, and a project in the repository they worked in. */
const withMachine = Effect.gen(function* () {
  const machine = computer(repository())
  const context = yield* Layer.build(
    services({
      database: ':memory:',
      worktreeRoot: join(machine.home, 'Althar'),
      appVersion: '0.0.0-test',
      deviceName: 'Test Mac',
      agents: fakeAgents(),
      secrets: Secrets.memory(),
      connectors: fakeConnectors({}),
      busy: { machine: ROOMY },
      checksAppear: Duration.zero,
      elsewhere: { home: machine.home, env: {} },
    }),
  )
  const channel = new MessageChannel()
  yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
  yield* Effect.forkScoped(
    Layer.launch(
      connection(
        emitterPort(channel.port1, (data) => data),
        { kind: 'window' },
      ),
    ).pipe(Effect.provideContext(context)),
  )
  const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
  const client = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
  const project = yield* client.OpenProject({
    commandId: commandId(),
    grant: yield* Context.get(context, Folders).allow(machine.repository),
  })
  const sql = <A extends object>(run: (sql: SqlClient.SqlClient) => Effect.Effect<ReadonlyArray<A>, unknown>) =>
    Effect.flatMap(SqlClient.SqlClient, run).pipe(Effect.provideContext(context as Context.Context<SqlClient.SqlClient>))
  return { client, project, machine, sql }
})

describe('bringing in what other tools left, where it can’t come in whole', () => {
  it.live('says what a project that isn’t there has nothing of, and a worktree the project already has its branch of', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, project, sql } = yield* withMachine
        const gone = yield* Effect.flip(client.LookElsewhere({ projectId: GONE }))
        assert.strictEqual(gone.reason, 'NotFound')
        const found = yield* client.LookElsewhere({ projectId: project.id })
        const lima = found.worktrees.find((one) => one.tool === 'conductor')
        const orca = found.worktrees.find((one) => one.tool === 'orca')
        // A task of Althar's is already on Conductor's branch; the project takes no base of its own.
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Lima, already' })
        yield* sql(
          (sql) =>
            sql`UPDATE folders SET branch = ${lima?.branch ?? ''}, branched_at = ${'2026-11-10T09:00:00.000Z'} WHERE task_id = ${task.id}`,
        )
        yield* sql((sql) => sql`UPDATE repository_bindings SET default_base_ref = NULL`)
        const brought = yield* client.BringIn({
          commandId: commandId(),
          projectId: project.id,
          worktrees: [lima?.key ?? '', orca?.key ?? ''],
          setups: [],
          conversations: [`claude_code:${sessionIds.inRoot}`, 'claude_code:not-here'],
          steps: [],
        })
        assert.deepStrictEqual(brought.failed, [
          { key: lima?.key ?? '', why: 'Its branch is “Lima, already”’s already.' },
          { key: 'claude_code:not-here', why: 'It isn’t on this computer any more.' },
        ])
        assert.strictEqual(brought.tasks.length, 1)
        assert.strictEqual(brought.asides.length, 1)
        // Orca's worktree came in as itself, on the default base.
        const [folder] = yield* sql(
          (sql) => sql<{ baseRef: string; path: string }>`SELECT base_ref, path FROM folders WHERE task_id = ${brought.tasks[0] ?? ''}`,
        )
        assert.deepStrictEqual(folder, { baseRef: 'main', path: orca?.path })
      }),
    ),
  )

  it.live('starts a worktree and a conversation with no commit to start from where the base it is bound to isn’t there', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, project, sql } = yield* withMachine
        yield* sql((sql) => sql`UPDATE repository_bindings SET default_base_ref = ${'nowhere'}`)
        const found = yield* client.LookElsewhere({ projectId: project.id })
        const hand = found.worktrees.find((one) => one.tool === 'hand')
        const brought = yield* client.BringIn({
          commandId: commandId(),
          projectId: project.id,
          worktrees: [hand?.key ?? ''],
          setups: [],
          conversations: [`claude_code:${sessionIds.inRoot}`],
          steps: [],
        })
        assert.deepStrictEqual(brought.failed, [])
        const rows = yield* sql(
          (sql) =>
            sql<{
              baseCommit: string | null
            }>`SELECT base_commit FROM folders WHERE task_id IN ${sql.in([...brought.tasks, ...brought.asides])}`,
        )
        assert.strictEqual(rows.length, 2)
        assert.isTrue(rows.every((row) => row.baseCommit === null))
      }),
    ),
  )
})

describe('what a worktree brought in tells its lead', () => {
  it.live('says a worktree with no name as made in its tool, and lists what it holds', () =>
    Effect.sync(() => {
      const said = describeWorktree({
        tool: 'cursor',
        path: '/work/tree',
        branch: null,
        head: 'a'.repeat(40),
        name: '',
        uncommitted: 1,
        unpushed: 2,
        pullRequest: { number: 7, url: 'https://github.com/acme/app/pull/7' },
      })
      assert.include(said, 'detached at aaaaaaaaaaaa, made in Cursor.')
      assert.include(
        said,
        'It has 1 file changed and not committed, 2 commits not pushed, its pull request, #7 (https://github.com/acme/app/pull/7).',
      )
      const calm = describeWorktree({
        tool: 'hand',
        path: '/work/tree',
        branch: 'feature/x',
        head: 'b'.repeat(40),
        name: 'x',
        uncommitted: 0,
        unpushed: null,
        pullRequest: null,
      })
      assert.include(calm, 'on its branch, feature/x, made by hand.')
      assert.notInclude(calm, 'It has')
    }),
  )
})

describe('calls that name something that is gone, as each says it', () => {
  it.live('refuses an issue draft changed with and without a priority, as the draft isn’t there', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* opened
        const change = { draftId: 'draft_gone', title: 'Retry', body: 'It retries.', labels: ['bug'] }
        const said = [
          yield* Effect.flip(client.ChangeIssueDraft({ commandId: commandId(), ...change })),
          yield* Effect.flip(client.ChangeIssueDraft({ commandId: commandId(), ...change, priority: 'high' })),
          yield* Effect.flip(client.ChangeIssueDraft({ commandId: commandId(), ...change, priority: null })),
        ]
        assert.isTrue(said.every((refused) => typeof refused.message === 'string' && refused.message !== ''))
      }),
    ),
  )

  it.live('refuses a one press, a move, an account sign-in and a run on what isn’t there, with or without what each may carry', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* opened
        // A press on a task or an attention that is gone settles nothing, and says nothing.
        yield* client.SettledWithOnePress({ commandId: commandId(), taskId: 'task_gone', action: 'done' })
        yield* client.SettledWithOnePress({ commandId: commandId(), attentionId: 'attn_gone', action: 'keep' })
        const calls = [
          Effect.flip(client.MoveTaskTo({ commandId: commandId(), taskId: 'task_gone', to: 'workspace' })),
          Effect.flip(
            client.MoveTaskTo({
              commandId: commandId(),
              taskId: 'task_gone',
              to: OTHER,
              lead: { model: 'a-model', effort: 'high' },
              fromLastTurn: true,
            }),
          ),
          Effect.flip(client.MoveTaskTo({ commandId: commandId(), taskId: 'task_gone', to: 'workspace', lead: {} })),
          Effect.flip(client.StartAccountSignIn({ commandId: commandId(), accountId: 'acct_gone', way: 'browser' })),
          Effect.flip(client.StartAccountSignIn({ commandId: commandId(), accountId: 'acct_gone', way: 'device', host: 'example.test' })),
          Effect.flip(client.RunProject({ commandId: commandId(), projectId: GONE, taskId: null, threadId: null })),
          Effect.flip(
            client.RunProject({
              commandId: commandId(),
              projectId: GONE,
              taskId: null,
              threadId: null,
              repository: 'api',
              branch: 'release/1',
            }),
          ),
          Effect.flip(client.RunProject({ commandId: commandId(), projectId: GONE, taskId: null, threadId: null, pullRequest: '#12' })),
          Effect.flip(client.SetTaskIssuePart({ commandId: commandId(), taskId: 'task_gone', partOf: true })),
        ]
        const refusals: Array<{ message: string }> = []
        const tags: Array<string> = []
        for (const [at, call] of calls.entries()) {
          const outcome = yield* Effect.exit(call)
          tags.push(`${at}:${outcome._tag}`)
          if (outcome._tag === 'Success') refusals.push(outcome.value)
        }
        assert.deepStrictEqual(
          tags.filter((tag) => !tag.endsWith('Success')),
          [],
        )
        assert.isTrue(refusals.every((refused) => typeof refused.message === 'string' && refused.message !== ''))
      }),
    ),
  )

  it.live('keeps a repository’s setup and its Work toward as the project’s settings change them', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, project, context } = yield* opened
        const [bound] = yield* Context.get(context, Projects).repositories(project.id)
        const repositoryId = bound?.id ?? ''
        yield* client.SetRepository({
          commandId: commandId(),
          projectId: project.id,
          repositoryId,
          setup: { copy: ['.env'], commands: ['bun install'] },
          workToward: null,
        })
        yield* client.SetRepository({ commandId: commandId(), projectId: project.id, repositoryId, setup: null })
        const unknown = yield* Effect.flip(
          client.SetRepository({ commandId: commandId(), projectId: project.id, repositoryId: 'repo_gone', workToward: 'release/1' }),
        )
        assert.isString(unknown.message)
      }),
    ),
  )
})
