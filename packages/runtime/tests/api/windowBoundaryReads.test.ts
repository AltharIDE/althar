import { isoAfter } from '@althar/testing'
import { execFileSync, spawn } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { once } from 'node:events'
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'
import { Readable, Writable } from 'node:stream'
import { MessageChannel } from 'node:worker_threads'

import { makeFakeService } from '@althar/connectors/testing'
import { Api, clientProtocol, emitterPort } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { AgentRequestFailed } from '@althar/provider-adapters'
import { fakeAgentMain } from '@althar/provider-adapters/testing'
import { holds } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Context, Duration, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'

import { connection, services } from '../../src/api/api'
import { text } from '../../src/api/plans'
import * as Runtime from '../../src/runtime'
import { Folders } from '../../src/workspace/projects/folders'
import { Instance } from '../../src/store/instance/instance'
import { Plans } from '../../src/workflow/plans/plans'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import { Secrets } from '../../src/connections/secrets'
import { addItem } from '../../src/store/threads/threads'
import type { WorkerExecution } from '../../src/store/plans/workerExecution'
import { callTool, fakeAgents, fakeConnectors, fakeSignInEnds, HOST, repository, ROOMY, until } from '../support/support'

const command = () => ({ commandId: `cmd_${randomBytes(16).toString('hex')}` })

const windowFor = (options: Partial<Runtime.RuntimeLayerOptions> = {}) =>
  Effect.gen(function* () {
    const root = mkdtempSync(join(tmpdir(), 'althar-window-'))
    // First made, so last gone: once the runtime below has stopped, and waited for, all it ran in the folder (its git above all).
    yield* Effect.addFinalizer(() => Effect.sync(() => rmSync(root, { recursive: true, force: true })))
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() =>
      Effect.sync(() => {
        channel.port1.close()
        channel.port2.close()
      }),
    )
    const context = yield* Layer.build(
      services({
        database: ':memory:',
        worktreeRoot: join(root, 'worktrees'),
        accountsRoot: join(root, 'accounts'),
        appVersion: '0.0.0-test',
        deviceName: 'Test workspace',
        agents: fakeAgents(),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        busy: { machine: ROOMY },
        countdown: Duration.hours(1),
        ...options,
      }),
    )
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
    const project = (path: string) => Effect.flatMap(grant(path), (grant) => client.OpenProject({ ...command(), grant }))
    const within = <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.provideContext(effect, context as Context.Context<R>)
    return { client, grant, project, within }
  })

const git = (cwd: string, ...args: ReadonlyArray<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@example.test', ...args], { cwd, stdio: ['ignore', 'pipe', 'pipe'] })
    .toString()
    .trim()

const goneTask = 'task_gone'
const goneProject = 'project_gone'
const workerId = `wrk_${'a'.repeat(32)}`
const LEAD = [{ key: 'implement' as const, agentId: 'codex', model: null, skipped: false }]

describe('window requests for features the workspace cannot provide', () => {
  it.live('reports the unavailable capability and lets a stale removal leave the merge line alone', () =>
    Effect.gen(function* () {
      const { client } = yield* windowFor()
      for (const request of [
        client.UpdateWorker({ ...command(), workerId }),
        client.CancelWorkerUpdate({ ...command(), workerId }),
        client.SetWorkerProjects({ ...command(), workerId, projectIds: [] }),
        client.AddWorker({ ...command(), publicKey: 'AQID', name: 'Build machine' }),
      ]) {
        assert.strictEqual((yield* Effect.flip(request)).reason, 'WorkersOff')
      }

      assert.deepStrictEqual(yield* client.ListProjectWorkers({ projectId: goneProject }), [])
      assert.isFalse(yield* client.OpenCode({ ...command(), threadId: 'gone', editor: 'zed', path: 'README.md' }))
      assert.deepStrictEqual(yield* client.GetStorageSize({ place: 'worktrees', refresh: true }), { state: 'failed' })

      const pull = { taskId: goneTask, url: `${HOST}/me/code/pull/1`, head: 'a'.repeat(40), press: 'merge-btn' }
      assert.strictEqual((yield* Effect.flip(client.MergeWhenGreen({ ...command(), ...pull }))).message, 'That task is gone.')
      yield* client.LeaveMergeLine({ ...command(), taskId: pull.taskId, url: pull.url, press: pull.press })
      assert.strictEqual(
        (yield* Effect.flip(client.Merge({ ...command(), taskId: pull.taskId, head: pull.head, bypassQueue: true, how: 'now' }))).message,
        'Ship the waiting commits before merging without the queue.',
      )
    }),
  )

  it.live('does not route stale project and thread requests to another project', () =>
    Effect.gen(function* () {
      const { client, project } = yield* windowFor()
      const open = yield* project(repository())
      assert.isNull(yield* client.GetProjectTracker({ projectId: open.id }))
      for (const request of [
        client.GetProjectTracker({ projectId: goneProject }),
        client.GetProjectRules({ projectId: goneProject }),
        client.GetProjectPulse({ projectId: goneProject }),
        client.GetProjectNotes({ projectId: goneProject }),
        client.ListContainers({ connectionId: 'connection_gone' }),
        client.TrustBot({ ...command(), taskId: goneTask, login: 'helper[bot]' }),
        client.PreferIssueCards({ ...command(), threadId: 'thread_gone', atOnce: true }),
        client.FindCode({ threadId: 'thread_gone', messages: [{ names: ['README.md'] }] }),
      ]) {
        assert.strictEqual((yield* Effect.flip(request)).reason, 'NotFound')
      }
      assert.isNull(yield* client.GetProjectTracker({ projectId: open.id }))
    }),
  )

  it.live('declines automatic worker placement when this workspace has no worker', () =>
    Effect.gen(function* () {
      const { client, project } = yield* windowFor()
      const open = yield* project(repository())
      const invalid = yield* Effect.flip(
        client.StartTask({
          ...command(),
          projectId: open.id,
          title: 'Build on a worker',
          workerId: 'auto',
          steps: LEAD,
        }),
      )
      assert.deepInclude(invalid, { reason: 'Invalid' })
      assert.match(invalid.message, /worker/i)
      assert.deepStrictEqual((yield* client.ListTasks({ projectId: open.id })).tasks, [])
    }),
  )
})

describe('worker management at the API', () => {
  it.live('forwards an empty assignment, deduplicates a project, and returns a worker’s own refusal', () =>
    Effect.gen(function* () {
      const assignments: Array<ReadonlyArray<string>> = []
      const starts: Array<string> = []
      const cancellations: Array<string> = []
      const { client, project } = yield* windowFor({
        workers: {
          list: () => [],
          open: () => Effect.die('An administrative call must not start a worker.'),
          update: (id) =>
            Effect.sync(() => {
              starts.push(id)
            }),
          cancelUpdate: (id) =>
            Effect.andThen(
              Effect.sync(() => {
                cancellations.push(id)
              }),
              Effect.fail('Update already started.'),
            ),
          admin: {
            add: (input) => Effect.fail(`Refusing ${input.name} at ${input.ssh ?? 'no address'}.`),
            code: () => Effect.fail('The worker port is busy.'),
            assign: (_worker, ids) =>
              Effect.sync(() => {
                assignments.push(ids)
              }),
          },
        },
      })
      const open = yield* project(repository())
      yield* client.SetWorkerProjects({ ...command(), workerId, projectIds: [] })
      yield* client.SetWorkerProjects({ ...command(), workerId, projectIds: [open.id, open.id] })
      const stale = yield* Effect.flip(client.SetWorkerProjects({ ...command(), workerId, projectIds: [open.id, goneProject] }))
      assert.strictEqual(stale.reason, 'NotFound')
      assert.deepStrictEqual(assignments, [[], [open.id]])

      yield* client.UpdateWorker({ ...command(), workerId })
      assert.deepInclude(yield* Effect.flip(client.CancelWorkerUpdate({ ...command(), workerId })), {
        reason: 'WorkerNotUpdated',
        message: 'Update already started.',
      })
      assert.deepStrictEqual(starts, [workerId])
      assert.deepStrictEqual(cancellations, [workerId])
      assert.deepInclude(
        yield* Effect.flip(
          client.AddWorker({
            ...command(),
            publicKey: 'AQID',
            name: '  Build machine  ',
            ssh: '  build.example.test  ',
          }),
        ),
        { reason: 'WorkerNotAdded', message: 'Refusing Build machine at build.example.test.' },
      )
    }),
  )
})

describe('repository and tracker selection at the API', () => {
  it.live('remembers a removed tracker and refuses to use a tracker as a code host', () =>
    Effect.gen(function* () {
      const { client, project, grant } = yield* windowFor({
        connectors: fakeConnectors({ linear: makeFakeService({ product: 'linear' }) }),
      })
      const folder = repository()
      const open = yield* project(folder)
      const tracker = yield* client.ConnectToken({ ...command(), product: 'linear', token: 'lin_api_test' })
      const binding = { connectionId: tracker.id, container: null }
      yield* client.SetProjectTracker({ ...command(), projectId: open.id, tracker: binding })
      assert.deepStrictEqual(yield* client.GetProjectTracker({ projectId: open.id }), { ...binding, gone: null })
      assert.strictEqual((yield* Effect.flip(client.ListHostRepositories({ connectionId: tracker.id }))).reason, 'NotFound')
      const checkout = yield* grant(folder)
      assert.strictEqual(
        (yield* Effect.flip(
          client.CloneRepository({
            ...command(),
            grant: checkout,
            from: { connectionId: tracker.id, path: ['team', 'repo'] },
          }),
        )).reason,
        'NotFound',
      )
      assert.strictEqual(
        (yield* Effect.flip(
          client.CloneRepository({
            ...command(),
            grant: checkout,
            from: { url: 'not a remote' },
          }),
        )).reason,
        'CloneRefused',
      )
      assert.isFalse(existsSync(join(folder, 'repo')))
      yield* client.Disconnect({ ...command(), connectionId: tracker.id })
      assert.deepStrictEqual(yield* client.GetProjectTracker({ projectId: open.id }), {
        ...binding,
        gone: { product: 'linear', webUrl: tracker.webUrl, workspace: tracker.workspace?.name ?? null },
      })
    }),
  )

  it.live('reads git’s own route for an unconnected clone and locates a project repository by its display slug', () =>
    Effect.gen(function* () {
      const source = repository()
      const parent = join(source, 'copies')
      mkdirSync(parent)
      const bare = join(source, 'origin.git')
      git(source, 'clone', '-q', '--bare', source, bare)
      const localConfig = join(parent, 'gitconfig')
      const url = 'https://git.example.test/dev/coast.git'
      writeFileSync(localConfig, `[url "${bare.replaceAll('\\', '/')}"]\n\tinsteadOf = ${url}\n`)
      const before = process.env.GIT_CONFIG_GLOBAL
      process.env.GIT_CONFIG_GLOBAL = localConfig
      yield* Effect.addFinalizer(() =>
        Effect.sync(() => {
          if (before === undefined) delete process.env.GIT_CONFIG_GLOBAL
          else process.env.GIT_CONFIG_GLOBAL = before
        }),
      )
      const { client, grant, project } = yield* windowFor({
        connectors: fakeConnectors({ linear: makeFakeService({ product: 'linear' }) }),
      })
      const clone = yield* client.CloneRepository({ ...command(), grant: yield* grant(parent), from: { url } })
      assert.strictEqual(basename(clone.path), 'coast')
      assert.strictEqual(git(clone.path, 'config', '--get', 'remote.origin.url'), url)
      const open = yield* project(clone.path)
      const listed = yield* client.GetRepositories({ projectId: open.id })
      const slug = listed[0]?.name ?? assert.fail('Expected the clone to be in the project.')
      const tracker = yield* client.ConnectToken({ ...command(), product: 'linear', token: 'lin_api_test' })
      const trackerOnly = {
        ...command(),
        connectionId: tracker.id,
        owner: { id: 'dev', name: 'Dev', kind: 'user' as const },
        name: 'coast',
        private: true,
      }
      const missing = yield* Effect.flip(
        client.PublishRepository({
          ...trackerOnly,
          at: { projectId: open.id, repositoryId: 'repo_gone' },
        }),
      )
      assert.match(missing.message, /repository/)
      const wrong = yield* Effect.flip(
        client.PublishRepository({
          ...trackerOnly,
          ...command(),
          at: { projectId: open.id, repositoryId: slug },
        }),
      )
      assert.strictEqual(wrong.reason, 'NotFound')
      assert.notStrictEqual(wrong.message, missing.message)
    }),
  )
})

describe('code names and search at the API', () => {
  it.live('reads coordinator code at the commit it referred to and current code for an unknown item', () =>
    Effect.gen(function* () {
      const folder = repository()
      const { client, project, within } = yield* windowFor()
      const open = yield* project(folder)
      const { threadId } = yield* client.GetCoordinator({ projectId: open.id })
      const first = git(folder, 'rev-parse', 'HEAD')
      const said = yield* within(addItem({ projectId: open.id as ProjectId, threadId }, 'agent_message', { text: 'See README.md' }))
      writeFileSync(join(folder, 'README.md'), '# New text\n')
      git(folder, 'add', 'README.md')
      execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@example.test', 'commit', '-qm', 'Change README'], {
        cwd: folder,
        env: { ...process.env, GIT_COMMITTER_DATE: isoAfter(365 * 24 * 3_600_000) },
      })
      const found = yield* client.FindCode({
        threadId,
        messages: [{ itemId: said, names: ['README.md'] }, { itemId: 'unknown_item', names: ['README.md'] }, { names: ['README.md'] }],
      })
      assert.strictEqual(found.place.kind, 'default')
      const [historical, missing, current] = found.messages.map((message) => message.found[0])
      assert.strictEqual(historical?.kind === 'file' ? historical.since?.commit : null, first)
      assert.isNull(missing?.kind === 'file' ? missing.since : undefined)
      assert.isNull(current?.kind === 'file' ? current.since : undefined)
      assert.deepInclude(yield* client.ReadCode({ threadId, path: 'README.md', commit: first }), { text: '# Meridian\n' })
      assert.deepInclude(yield* client.ReadCode({ threadId, path: 'README.md' }), { text: '# New text\n' })
    }),
  )

  it.live('reports a real active lead in the search documents and keeps unrelated tasks out of a filtered search', () =>
    Effect.gen(function* () {
      const { client, project } = yield* windowFor({ agents: fakeAgents({ holds: holds() }) })
      const open = yield* project(repository())
      const running = yield* client.StartTask({
        ...command(),
        projectId: open.id,
        title: 'Fix the retry jitter',
        description: 'Work on retry. [lead:slowly]',
        steps: LEAD,
        end: null,
      })
      const other = yield* client.CreateTask({ ...command(), projectId: open.id, title: 'Update the logo' })
      yield* until(client.GetThread({ threadId: running.threadId }), (thread) => thread.session?.turnRunning === true)
      const docs = yield* client.GetSearchDocuments({})
      assert.include(docs.documents.find((one) => one.taskId === running.id && one.kind === 'task')?.state ?? '', 'running')
      assert.isTrue(docs.documents.some((one) => one.taskId === other.id))
      const search = yield* client.GetSearchDocuments({ search: { text: 'jitter', projectId: open.id, kinds: ['task'] } })
      assert.deepStrictEqual(
        search.documents.map((document) => document.taskId),
        [running.id],
      )
    }),
  )
})

describe('the window records how it answers a task', () => {
  it.live('shows a Local branch mismatch and records the particular card the person answered', () =>
    Effect.gen(function* () {
      const folder = repository()
      const { client, project, within } = yield* windowFor()
      const open = yield* project(folder)
      const projectId = open.id as ProjectId
      // Keep the project's known default on main while the person's own checkout moves on.
      git(folder, 'checkout', '-qb', 'person-branch')
      const taskId = yield* within(
        Effect.gen(function* () {
          const instance = yield* Instance
          const task = yield* (yield* Projects).createTask({
            envelope: yield* Runtime.envelope('task.create', {}),
            projectId,
            title: 'Use the working checkout',
            draft: true,
            worksIn: 'checkout',
          })
          const plans = yield* Plans
          const plan = yield* plans.propose({
            projectId,
            taskId: task.taskId,
            steps: LEAD,
            reason: null,
            actorId: instance.personId,
            held: true,
            end: null,
            worksIn: 'checkout',
          })
          assert.strictEqual(yield* plans.start(plan, instance.personId), 'waiting')
          return task.taskId
        }),
      )
      const board = yield* client.GetBoard({ projectId })
      const card =
        board.calls.find((call) => call.taskId === taskId && call.kind === 'checkout') ?? assert.fail('Expected a checkout call.')
      assert.match(card.title, /is on another branch/)
      assert.deepInclude(card.checkout, { holdup: 'branch', branch: 'person-branch' })
      yield* client.SettledWithOnePress({ ...command(), attentionId: card.id, action: 'carry_on' })
      yield* client.SeeTask({ ...command(), taskId })
      yield* client.SettledWithOnePress({ ...command(), taskId, action: 'carry_on' })
      const presses = yield* within(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql<{ taskId: string; unopened: number }>`
          SELECT task_id, unopened FROM one_press_settles ORDER BY rowid
        `
        }),
      )
      assert.deepStrictEqual(
        presses.map((press) => [press.taskId, press.unopened]),
        [
          [taskId, 1],
          [taskId, 0],
        ],
      )
      assert.strictEqual(git(folder, 'branch', '--show-current'), 'person-branch')
    }),
  )

  it.live('sends both issue preferences to the coordinator and to the lead on the open task', () =>
    Effect.gen(function* () {
      const { client, project, within } = yield* windowFor({ agents: fakeAgents({ holds: holds() }) })
      const open = yield* project(repository())
      yield* client.GetCoordinator({ projectId: open.id })
      const task = yield* client.StartTask({
        ...command(),
        projectId: open.id,
        title: 'Work on the issue',
        description: '[lead:slowly]',
        steps: LEAD,
        end: null,
      })
      yield* until(client.GetThread({ threadId: task.threadId }), (thread) => thread.session?.turnRunning === true)
      yield* client.PreferIssueCards({ ...command(), threadId: task.threadId, atOnce: true })
      yield* client.PreferIssueCards({ ...command(), threadId: task.threadId, atOnce: false })
      const words = yield* within(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql<{ threadId: string; body: string }>`SELECT thread_id, body FROM user_inputs
          WHERE body IN ${sql.in([text.issuesAtOnce, text.issuesAskFirst, text.leadIssuesAtOnce, text.leadIssuesAskFirst])}
          ORDER BY rowid
        `
        }),
      )
      assert.deepStrictEqual(
        words.map((one) => [one.threadId === task.threadId, one.body]),
        [
          [false, text.issuesAtOnce],
          [true, text.leadIssuesAtOnce],
          [false, text.issuesAskFirst],
          [true, text.leadIssuesAskFirst],
        ],
      )
    }),
  )
})

describe('a window without a task folder or with several repositories', () => {
  it.live('opens a named file from the combined folder and skips links out of it', () =>
    Effect.gen(function* () {
      const opens: Array<ReadonlyArray<string | number | null>> = []
      // Made before the window, so it goes after it: the runtime has stopped all it ran in it before the folder goes.
      const root = mkdtempSync(join(tmpdir(), 'althar-multi-'))
      yield* Effect.addFinalizer(() => Effect.sync(() => rmSync(root, { recursive: true, force: true })))
      const { client, project } = yield* windowFor({
        editors: {
          list: () => [{ id: 'zed', name: 'Zed' }],
          open: (editor, folder, file, line) =>
            Effect.sync(() => {
              opens.push([editor, folder, file, line])
              return true
            }),
        },
      })
      git(root, 'clone', '-q', repository(), 'api')
      git(root, 'clone', '-q', repository(), 'web')
      const opened = yield* project(root)
      const task = yield* client.CreateTask({
        ...command(),
        projectId: opened.id,
        title: 'Change both repositories',
        repositories: ['api', 'web'],
      })
      const thread = yield* client.GetThread({ threadId: task.threadId })
      const worktree = realpathSync(thread.task.worktree ?? assert.fail('Expected the task folder.'))
      const holder = existsSync(join(worktree, 'api', 'README.md')) ? worktree : dirname(worktree)
      const site = join(holder, 'api')
      const path = 'api/README.md'
      assert.isTrue(yield* client.OpenCode({ ...command(), threadId: task.threadId, editor: 'zed', path }))
      assert.deepStrictEqual(opens, [['zed', dirname(site), join(site, 'README.md'), null]])

      if (process.platform !== 'win32') {
        symlinkSync(join(root, 'web', 'README.md'), join(site, 'link.md'))
        assert.isFalse(yield* client.OpenCode({ ...command(), threadId: task.threadId, editor: 'zed', path: 'api/link.md' }))
        assert.lengthOf(opens, 1)
      }
    }),
  )

  it.live('reports an absent default ref with no relocated file from a different branch', () =>
    Effect.gen(function* () {
      const folder = repository()
      const { client, project, within } = yield* windowFor()
      const open = yield* project(folder)
      const { threadId } = yield* client.GetCoordinator({ projectId: open.id })
      git(folder, 'branch', '-m', 'elsewhere')
      const named = yield* client.FindCode({ threadId, messages: [{ names: ['README.md'] }] })
      assert.deepStrictEqual(named.place.repositories, [])
      assert.deepInclude(yield* Effect.flip(client.ReadCode({ threadId, path: 'README.md' })), { reason: 'NotFound' })
      assert.deepInclude(yield* Effect.flip(within(Effect.flatMap(Queries, (queries) => queries.document(threadId, 'README.md')))), {
        kind: 'document',
      })
    }),
  )
})

describe('what belongs on a worker and what comes from the workspace copy', () => {
  it.live('reads the workspace copy after the worker releases it, and does not open it in a workspace editor', () =>
    Effect.gen(function* () {
      let onWorker = false
      const workerReads: Array<string> = []
      const { client, project } = yield* windowFor({
        workers: {
          list: () => [
            {
              workerId,
              busy: false,
              providers: ['codex'],
              readiness: {
                sandbox: { starts: true },
                tools: [{ name: 'git', version: '2.49.0' }],
                models: [],
                agents: [{ providerId: 'codex', starts: true }],
              },
            },
          ],
          holds: () => onWorker,
          open: () =>
            Effect.gen(function* () {
              const child = spawn('bun', [fakeAgentMain], { cwd: repository(), stdio: ['pipe', 'pipe', 'ignore'] })
              const exited = once(child, 'exit')
              const stop = Effect.promise(async () => {
                if (child.exitCode === null && child.signalCode === null) child.kill()
                await exited
              })
              yield* Effect.addFinalizer(() => stop)
              return {
                path: repository(),
                toolPort: 0,
                transport: {
                  _tag: 'Remote',
                  stdin: Writable.toWeb(child.stdin),
                  stdout: Readable.toWeb(child.stdout) as ReadableStream<Uint8Array>,
                  exited: Effect.promise(() =>
                    exited.then(([code, signal]) => ({ code: code as number | null, signal: signal as string | null })),
                  ),
                  stop,
                } satisfies WorkerExecution['transport'],
                checkpoint: Effect.void,
              }
            }),
          readFile: ({ path }) =>
            Effect.sync(() => {
              workerReads.push(path)
            }).pipe(
              Effect.andThen(
                Effect.fail(
                  new AgentRequestFailed({
                    method: 'readFile',
                    failure: 'invalid_request',
                    message: 'The worker no longer has that file.',
                  }),
                ),
              ),
            ),
        },
        editors: {
          list: () => [{ id: 'zed', name: 'Zed' }],
          open: () => Effect.die('A worker task must not open in the workspace editor.'),
        },
      })
      const opened = yield* project(repository())
      const task = yield* client.StartTask({
        ...command(),
        projectId: opened.id,
        title: 'Keep the worker copy',
        workerId,
        steps: LEAD,
        end: null,
      })
      yield* until(client.GetThread({ threadId: task.threadId }), (view) => view.task.workerId === workerId)
      const read = { projectId: opened.id, taskId: task.id, relativePath: 'README.md' }
      const file = yield* client.ReadWorkerFile(read)
      const body = '# Meridian\n'
      assert.deepStrictEqual(file, {
        sha256: createHash('sha256').update(body).digest('hex'),
        size: Buffer.byteLength(body),
        bodyBase64: Buffer.from(body).toString('base64'),
      })
      assert.deepInclude(yield* Effect.flip(client.ReadWorkerFile({ ...read, relativePath: 'missing.md' })), {
        reason: 'NotFound',
        message: 'The task has no file at missing.md.',
      })
      assert.isFalse(yield* client.OpenCode({ ...command(), editor: 'zed', threadId: task.threadId, path: 'README.md' }))
      assert.deepStrictEqual(workerReads, [])
      onWorker = true
      assert.deepInclude(yield* Effect.flip(client.ReadWorkerFile(read)), {
        reason: 'NotFound',
        message: 'The worker no longer has that file.',
      })
      assert.deepStrictEqual(workerReads, ['README.md'])
    }),
  )
})

describe('account and storage reads for the workspace', () => {
  it.live('shows when a sign-in ends, and distinguishes a distant expiry from an imminent one', () =>
    Effect.gen(function* () {
      yield* Effect.addFinalizer(() =>
        Effect.sync(() => {
          fakeSignInEnds.delete('claude-code')
        }),
      )
      const { client } = yield* windowFor()
      const account = (endsAt: string) =>
        Effect.gen(function* () {
          fakeSignInEnds.set('claude-code', endsAt)
          const status = yield* client.Status({ recheck: true })
          return status.agents.find((agent) => agent.id === 'claude-code')?.accounts[0]
        })
      const later = new Date(Date.now() + 10 * 86_400_000).toISOString()
      const soon = new Date(Date.now() + 2 * 86_400_000).toISOString()
      assert.deepInclude(yield* account(later), { endsAt: later, endsSoon: false })
      assert.deepInclude(yield* account(soon), { endsAt: soon, endsSoon: true })
    }),
  )

  it.live('measures a configured store and reports the logs’ absence', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-storage-'))
      yield* Effect.addFinalizer(() => Effect.sync(() => rmSync(profile, { recursive: true, force: true })))
      writeFileSync(join(profile, 'data'), Buffer.alloc(4096, 0xff))
      const { client } = yield* windowFor({ storage: { profile, logs: join(profile, 'logs') } })
      const measured = yield* client.GetStorageSize({ place: 'profile', refresh: true })
      assert.strictEqual(measured.state, 'done')
      assert.isAtLeast(measured.state === 'done' ? measured.bytes : 0, 4096)
      assert.deepStrictEqual(yield* client.GetStorageSize({ place: 'logs', refresh: false }), { state: 'missing' })
    }),
  )
})

describe('issue draft priority at the API', () => {
  it.live('keeps a priority on an edit that omits it, and clears it when the window explicitly sends null', () =>
    Effect.gen(function* () {
      const linear = makeFakeService({ product: 'linear' })
      linear.addContainer({ id: 'team-1', key: 'MER', name: 'Meridian' })
      const { client, project, within } = yield* windowFor({ connectors: fakeConnectors({ linear }) })
      const opened = yield* project(repository())
      const tracker = yield* client.ConnectToken({ ...command(), product: 'linear', token: 'lin_api_test' })
      yield* client.SetProjectTracker({
        ...command(),
        projectId: opened.id,
        tracker: {
          connectionId: tracker.id,
          container: { id: 'team-1', name: 'Meridian' },
        },
      })
      const { threadId } = yield* client.GetCoordinator({ projectId: opened.id })
      const drafted = yield* within(
        callTool(
          {
            role: 'coordinator',
            projectId: opened.id,
            threadId,
            sessionId: 'no-session',
            taskId: null,
          },
          'draft_issue',
          { title: 'Check the traffic reports', priority: 'high' },
        ),
      )
      assert.match(drafted, /^Drafted the issue/)
      const card = () =>
        Effect.map(
          client.GetCoordinator({ projectId: opened.id }),
          (thread) => thread.items.find((item) => item.kind === 'issue_draft')?.content ?? assert.fail('Expected a draft card.'),
        )
      const initial = yield* card()
      assert.strictEqual(initial.priority, 'high')
      const draftId = initial.draftId
      yield* client.ChangeIssueDraft({
        ...command(),
        draftId,
        title: 'Check the traffic reports',
        body: 'Include the weekend.',
        labels: [],
      })
      assert.strictEqual((yield* card()).priority, 'high')
      yield* client.ChangeIssueDraft({
        ...command(),
        draftId,
        title: 'Check the traffic reports',
        body: 'Include the weekend.',
        labels: [],
        priority: null,
      })
      assert.isNull((yield* card()).priority)
      assert.deepStrictEqual(linear.created, [])
    }),
  )
})
