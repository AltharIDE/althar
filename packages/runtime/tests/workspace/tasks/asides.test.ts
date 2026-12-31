import { randomBytes } from 'node:crypto'
import { existsSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort } from '@althar/contracts'
import { makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import type { FakeAgentOptions } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Context, Duration, Effect, Layer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'
import { until } from '@althar/testing/effect'

import { connection, services } from '../../../src/api/api'
import { Busy } from '../../../src/workflow/busy/busy'
import { Changes } from '../../../src/workflow/changes/changes'
import { Folders } from '../../../src/workspace/projects/folders'
import { Instance } from '../../../src/store/instance/instance'
import { Secrets } from '../../../src/connections/secrets'
import { Setups } from '../../../src/workspace/launches/setups'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { addItem } from '../../../src/store/threads/threads'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'

import { callTool, fakeAgents, fakeConnectors, repository, ROOMY, settle } from '../../support/support'

/*
 * An aside the person opens with + (docs/decisions/tasks.md, "Asides"), through the API as the window starts one: made on
 * Scratch by the id the window made, its lead started at once and waiting for the person's first words, which go out with its
 * light brief in one turn; that turn's reply is the answer, and ends its step with no report and no reminder to give one.
 *
 * Its prompt is held to a budget: a lead's whole brief, with its finish_step and evidence rules, was most of what made a plain
 * "hi" take 16 seconds (three model calls and 30K tokens written to the model's cache, where one call and the brief alone now
 * do), and a brief that grows past it again costs every aside's first answer.
 */

/** The most an aside's first prompt may be, in characters: its brief and the person's words, with the notes of a busy project. */
const ASIDE_PROMPT_MOST = 6_000

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

const connectedWith = (options: FakeAgentOptions = {}) =>
  Effect.gen(function* () {
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    const context = yield* Layer.build(
      services({
        database: ':memory:',
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: fakeAgents(options),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({ github: makeFakeService() }),
        accountsRoot: mkdtempSync(join(tmpdir(), 'althar-accounts-')),
        artifactsRoot: mkdtempSync(join(tmpdir(), 'althar-artifacts-')),
        busy: { machine: ROOMY },
        checksAppear: Duration.zero,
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
    const store = <A, E, R>(effect: Effect.Effect<A, E, R>) => effect.pipe(Effect.provideContext(context as Context.Context<R>))
    const grant = yield* Context.get(context, Folders).allow(repository())
    const project = yield* client.OpenProject({ commandId: commandId(), grant })
    return { client, store, project }
  })

const connected = connectedWith()

const sqlOf = <A extends object>(query: (sql: SqlClient.SqlClient) => Effect.Effect<ReadonlyArray<A>, unknown>) =>
  Effect.flatMap(SqlClient.SqlClient, query)

describe('an aside opened with +', () => {
  it.live('starts from the composer in a project of two repositories with both available', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store, project } = yield* connected
        const other = repository()
        const grant = yield* store(Effect.flatMap(Folders, (folders) => folders.allow(other)))
        yield* client.AddRepositories({ commandId: commandId(), projectId: project.id, grant })

        // The composer supplies no repository choice, including when it sends the first words with the aside.
        const aside = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'A quick question',
          description: 'How do these fit together?',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          chat: true,
        })
        const folders = yield* store(
          sqlOf((sql) => sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${aside.id} ORDER BY path`),
        )
        assert.lengthOf(folders, 2)
        yield* until(client.GetThread({ threadId: aside.threadId }), (thread) => thread.items.some((item) => item.kind === 'agent_message'))
        const [turn] = yield* store(
          sqlOf((sql) => sql<{ prompt: string }>`SELECT prompt FROM turn_deliveries WHERE thread_id = ${aside.threadId}`),
        )
        for (const folder of folders) {
          assert.isTrue(existsSync(join(folder.path, 'README.md')))
          assert.include(turn?.prompt ?? '', folder.path)
        }
      }),
    ),
  )

  it.live('starts and answers outside a full task queue, takes no place, and counts again once made a task', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store, project } = yield* connected
        yield* client.SetAgentsAtOnce({ commandId: commandId(), count: 1 })
        const start = (title: string, chat = false) =>
          client.StartTask({
            commandId: commandId(),
            projectId: project.id,
            title,
            ...(chat ? { chat: true } : { description: '[lead:wait]' }),
            steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          })
        const working = yield* start('The task using the one place')
        yield* until(client.GetThread({ threadId: working.threadId }), (thread) => thread.session?.turnRunning === true)
        const waiting = yield* start('The task waiting for it')
        assert.isNotNull((yield* client.GetThread({ threadId: waiting.threadId })).task.queued)

        const aside = yield* start('', true)
        yield* until(client.GetThread({ threadId: aside.threadId }), (thread) => thread.session?.state === 'active')
        yield* client.Send({ commandId: commandId(), threadId: aside.threadId, body: 'hi', disposition: 'after_current' })
        yield* until(client.GetThread({ threadId: aside.threadId }), (thread) => thread.items.some((item) => item.kind === 'agent_message'))
        assert.isNull((yield* client.GetThread({ threadId: aside.threadId })).task.queued)
        assert.strictEqual((yield* store(Effect.flatMap(Busy, (busy) => busy.now))).busy, 1)
        assert.deepStrictEqual(
          (yield* store(Effect.flatMap(Busy, (busy) => busy.order))).map((one) => one.taskId),
          [waiting.id],
        )

        // Its next turn takes no place either; making it work puts it back among the task agents.
        yield* client.Send({ commandId: commandId(), threadId: aside.threadId, body: '[lead:wait]', disposition: 'after_current' })
        yield* until(client.GetThread({ threadId: aside.threadId }), (thread) => thread.session?.turnRunning === true)
        const another = yield* start('', true)
        yield* until(client.GetThread({ threadId: another.threadId }), (thread) => thread.session?.state === 'active')
        assert.strictEqual((yield* store(Effect.flatMap(Busy, (busy) => busy.now))).busy, 1)
        yield* client.ShelveTask({ commandId: commandId(), taskId: aside.id, shelf: null })
        assert.strictEqual((yield* store(Effect.flatMap(Busy, (busy) => busy.now))).busy, 2)
        // A persisted wait is reconsidered too: it starts even though the task places remain taken.
        yield* client.ShelveTask({ commandId: commandId(), taskId: waiting.id, shelf: 'scratch' })
        yield* until(client.GetThread({ threadId: waiting.threadId }), (thread) => thread.session?.turnRunning === true)
        assert.isEmpty(yield* store(Effect.flatMap(Busy, (busy) => busy.order)))
        assert.strictEqual((yield* store(Effect.flatMap(Busy, (busy) => busy.now))).busy, 2)
      }),
    ),
  )

  it.live(
    'is made on Scratch by the window’s id, its lead waiting for the first words, which its light brief goes out with in one turn that ends it',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const { client, store, project } = yield* connected
          const taskId = `task_${randomBytes(16).toString('hex')}`
          const aside = yield* client.StartTask({
            commandId: commandId(),
            projectId: project.id,
            title: '',
            steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
            chat: true,
            taskId,
          })
          // The window's own id, so its one pill was keyed by it before this answered.
          assert.strictEqual(aside.id, taskId)
          // On Scratch in the transaction that made it: never on the board, even for a moment.
          const events = yield* store(
            sqlOf((sql) => sql<{ type: string }>`SELECT type FROM record_events WHERE aggregate_id = ${taskId} ORDER BY sequence`),
          )
          assert.deepStrictEqual(
            events.slice(0, 2).map((event) => event.type),
            ['task.created', 'task.shelved'],
          )
          const board = yield* client.GetBoard({ projectId: project.id })
          const card = board.tasks.find((task) => task.taskId === taskId)
          assert.isTrue(card?.scratch)
          assert.isTrue(card?.unsaid)
          // Its lead starts at once, and waits: nothing goes to it before the person's words.
          yield* until(client.GetThread({ threadId: aside.threadId }), (thread) => thread.session?.state === 'active')
          const turns = () =>
            store(
              sqlOf(
                (sql) => sql<{ prompt: string; state: string }>`
                SELECT prompt, state FROM turn_deliveries WHERE thread_id = ${aside.threadId} ORDER BY requested_at`,
              ),
            )
          assert.isEmpty(yield* turns())

          // Its first words name it and go to its thread, as the window sends them.
          yield* client.RenameTask({ commandId: commandId(), taskId, title: 'hi' })
          yield* client.Send({ commandId: commandId(), threadId: aside.threadId, body: 'hi', disposition: 'after_current' })
          // Its turn's reply ends its step: the run is over, with no reminder to report, and no report.
          yield* until(store(sqlOf((sql) => sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${taskId}`)), (runs) =>
            runs.some((run) => run.state === 'succeeded'),
          )
          const delivered = yield* turns()
          assert.lengthOf(delivered, 1)
          const [first] = delivered
          const prompt = first?.prompt ?? ''
          // The brief and the words, together, and light: none of a task's step to report, its thread or the coordinator's news.
          assert.include(prompt, "You are an aside of this project's coordinator")
          assert.isTrue(prompt.endsWith('hi'))
          assert.isBelow(prompt.length, ASIDE_PROMPT_MOST)
          for (const heavy of ["call Althar's finish_step tool", 'gather evidence', 'The thread so far', 'Since you last spoke'])
            assert.notInclude(prompt, heavy)
          const thread = yield* client.GetThread({ threadId: aside.threadId })
          assert.isFalse(thread.items.some((item) => item.kind === 'step_result'))
          assert.isEmpty(thread.reports)
          // Said in, it is an aside like any other, with its pill.
          const after = (yield* client.GetBoard({ projectId: project.id })).tasks.find((task) => task.taskId === taskId)
          assert.strictEqual(after?.title, 'hi')
          assert.isUndefined(after?.unsaid)
          // No card of it in the coordinator's conversation.
          const coordinator = yield* client.GetCoordinator({ projectId: project.id })
          assert.isFalse(coordinator.items.some((item) => item.kind === 'task' && item.content.taskId === taskId))
        }),
      ),
  )

  it.live('never spins its project’s ring while its lead waits for the first words, and does once its lead is at a turn', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store, project } = yield* connected
        const working = Effect.map(client.ListProjects(), (list) => list.projects.find((one) => one.id === project.id)?.working)
        const aside = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: '',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          chat: true,
        })
        yield* until(client.GetThread({ threadId: aside.threadId }), (thread) => thread.session?.state === 'active')
        // Its run says it runs, its step is under way and its session is active, as an empty chat's are for days: no agent
        // is at work, so the project isn't working.
        const [rows] = yield* store(
          sqlOf(
            (sql) => sql<{ run: string; attempt: string; session: string; turns: number }>`
            SELECT (SELECT state FROM runs WHERE task_id = ${aside.id}) AS run,
              (SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
                JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${aside.id}) AS attempt,
              (SELECT state FROM provider_sessions WHERE thread_id = ${aside.threadId}) AS session,
              (SELECT count(*) FROM turn_deliveries WHERE thread_id = ${aside.threadId}) AS turns`,
          ),
        )
        assert.deepStrictEqual(rows, { run: 'running', attempt: 'running', session: 'active', turns: 0 })
        assert.strictEqual(yield* working, 0)

        // Spoken to, its lead at a turn: it is.
        yield* client.Send({ commandId: commandId(), threadId: aside.threadId, body: '[lead:wait]', disposition: 'after_current' })
        yield* until(client.GetThread({ threadId: aside.threadId }), (thread) => thread.session?.turnRunning === true)
        assert.strictEqual(yield* working, 1)
        // Its turn over, its lead waiting on the person again: it isn't.
        yield* client.Interrupt({ commandId: commandId(), threadId: aside.threadId })
        yield* until(client.GetThread({ threadId: aside.threadId }), (thread) => thread.session?.turnRunning !== true)
        assert.strictEqual(yield* working, 0)
      }),
    ),
  )

  it.live('reads a line its thread keeps for Althar alone, as a window does each one it hears changed, as nothing to show', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store, project } = yield* connected
        const aside = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Which file holds the retry?',
          description: 'Which file holds the retry?',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          chat: true,
        })
        // What its lead could see, as its session's start keeps it: the window hears it was added, and reads it by its id.
        const id = yield* store(
          addItem({ projectId: project.id as ProjectId, threadId: aside.threadId }, 'notice', {
            source: 'runtime',
            severity: 'info',
            role: 'skills',
            lead: 'Fake codex',
            title: 'Fake codex could see a skill',
            skills: [],
          }),
        )
        assert.isNull(yield* client.GetThreadItem({ threadId: aside.threadId, itemId: id }))
        // One that isn't there at all is still not found.
        const missing = yield* Effect.flip(client.GetThreadItem({ threadId: aside.threadId, itemId: 'item_missing' }))
        assert.strictEqual(missing.reason, 'NotFound')
      }),
    ),
  )

  it.live(
    'never installs or sets up, as it is made, before its turns or asked to; its lead is told it becomes a task, and made one, it is set up',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const { client, store, project } = yield* connected
          // The repository's recorded setup, as a lead records it: what every task's worktree gets before its lead starts.
          const recorded = { copy: [], commands: ['echo installed > installed.txt'], at: '2026-11-12T00:00:00.000Z', taskId: null }
          yield* store(
            sqlOf(
              (sql) => sql`UPDATE repository_bindings SET recorded_setup = ${JSON.stringify(recorded)} WHERE project_id = ${project.id}`,
            ),
          )
          const taskId = `task_${randomBytes(16).toString('hex')}`
          const aside = yield* client.StartTask({
            commandId: commandId(),
            projectId: project.id,
            title: '',
            steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
            chat: true,
            taskId,
          })
          yield* client.Send({ commandId: commandId(), threadId: aside.threadId, body: 'hi', disposition: 'after_current' })
          yield* until(store(sqlOf((sql) => sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${taskId}`)), (runs) =>
            runs.some((run) => run.state === 'succeeded'),
          )
          const copy = () =>
            store(sqlOf((sql) => sql<{ setup: string | null; path: string }>`SELECT setup, path FROM folders WHERE task_id = ${taskId}`))
          // Asked as a turn asks, and as a folder brought back asks: nothing of it is set up, and nothing ran in it.
          yield* store(Effect.flatMap(Setups, (setups) => setups.ready(taskId)))
          const [made] = yield* copy()
          assert.isNull(made?.setup ?? null)
          assert.isFalse(existsSync(join(made?.path ?? '', 'installed.txt')))
          const thread = yield* client.GetThread({ threadId: aside.threadId })
          assert.isFalse(thread.items.some((item) => item.kind === 'setup'))
          // Its lead asks for an install, or for the project, a branch or a task running: each is a build, so a task's.
          const [session] = yield* store(
            sqlOf((sql) => sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${aside.threadId} LIMIT 1`),
          )
          const lead: ToolAccess = { role: 'lead', projectId: project.id, threadId: aside.threadId, sessionId: session?.id ?? '', taskId }
          for (const [tool, args] of [
            ['install_dependencies', {}],
            ['run_project', {}],
            ['run_project', { branch: 'main' }],
          ] as const) {
            const said = yield* store(callTool(lead, tool, args))
            assert.include(said, 'an aside never installs', tool)
            assert.include(said, 'Make it a task', tool)
          }
          // The person's own Run of its copy says so in their words.
          const run = yield* Effect.flip(
            client.RunProject({ commandId: commandId(), projectId: project.id, taskId, threadId: aside.threadId }),
          )
          assert.include(run.message, 'Make it a task to run it')
          assert.isNull((yield* copy())[0]?.setup ?? null)
          // Made a task, it is work: its copy is set up behind, as the person's press lands.
          yield* client.ShelveTask({ commandId: commandId(), taskId, shelf: null })
          yield* until(copy(), (rows) => rows[0]?.setup != null)
          assert.isTrue(existsSync(join(made?.path ?? '', 'installed.txt')))
        }),
      ),
  )

  const recordSetup = (projectId: string) =>
    sqlOf(
      (sql) =>
        sql`UPDATE repository_bindings SET recorded_setup = ${JSON.stringify({ copy: [], commands: ['echo installed > installed.txt'], at: '2026-11-12T00:00:00.000Z', taskId: null })} WHERE project_id = ${projectId}`,
    )

  const leadOn = (projectId: string, taskId: string, threadId: string) =>
    Effect.map(
      sqlOf((sql) => sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY started_at DESC LIMIT 1`),
      ([session]): ToolAccess => ({ role: 'lead', projectId, threadId, sessionId: session?.id ?? '', taskId }),
    )

  const prompts = (threadId: string) =>
    sqlOf((sql) => sql<{ prompt: string }>`SELECT prompt FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY requested_at`)

  const callsOf = (taskId: string) =>
    sqlOf((sql) => sql<{ state: string }>`SELECT state FROM attention_requests WHERE task_id = ${taskId} AND kind = 'stuck'`)

  it.live('made a task, carries on by itself where its lead waited only for that, and still waits where it asked something else', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store, project } = yield* connected
        // Its lead still in its first turn as it asks, and as the person presses: the press is heard all the same.
        const asking = (title: string, question: Record<string, unknown>) =>
          Effect.gen(function* () {
            const aside = yield* client.StartTask({
              commandId: commandId(),
              projectId: project.id,
              title,
              description: `${title} [lead:wait]`,
              steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
              chat: true,
            })
            yield* until(client.GetThread({ threadId: aside.threadId }), (thread) => thread.session?.turnRunning === true)
            const lead = yield* store(leadOn(project.id, aside.id, aside.threadId))
            yield* store(callTool(lead, 'wait_for_person', { question: 'Can you?', ...question }))
            assert.deepStrictEqual(
              (yield* store(callsOf(aside.id))).map((call) => call.state),
              ['open'],
            )
            yield* client.ShelveTask({ commandId: commandId(), taskId: aside.id, shelf: null })
            // Its turn ends only after the press.
            yield* client.Interrupt({ commandId: commandId(), threadId: aside.threadId })
            return aside
          })
        const waited = yield* asking('Take the screenshots', { make_it_a_task: true })
        yield* until(store(prompts(waited.threadId)), (rows) => rows.some((row) => row.prompt.includes('This is a task now, which is all')))
        assert.deepStrictEqual(
          (yield* store(callsOf(waited.id))).map((call) => call.state),
          ['answered'],
        )
        const other = yield* asking('Pick a colour', {})
        assert.deepStrictEqual(
          (yield* store(callsOf(other.id))).map((call) => call.state),
          ['open'],
        )
        assert.lengthOf(yield* store(prompts(other.threadId)), 1)
      }),
    ),
  )

  it.live(
    'carries on once made a task where its lead said so after its first answer, with no step open, unless the person wrote since',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const { client, store, project } = yield* connected
          const answered = (title: string) =>
            Effect.gen(function* () {
              const aside = yield* client.StartTask({
                commandId: commandId(),
                projectId: project.id,
                title,
                description: title,
                steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
                chat: true,
              })
              yield* until(store(sqlOf((sql) => sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${aside.id}`)), (runs) =>
                runs.some((run) => run.state === 'succeeded'),
              )
              const lead = yield* store(leadOn(project.id, aside.id, aside.threadId))
              const said = yield* store(callTool(lead, 'wait_for_person', { question: 'Make it a task?', make_it_a_task: true }))
              assert.include(said, 'once they press it, you carry on')
              return aside
            })
          const waited = yield* answered('Where is the retry?')
          yield* client.ShelveTask({ commandId: commandId(), taskId: waited.id, shelf: null })
          yield* until(store(prompts(waited.threadId)), (rows) =>
            rows.some((row) => row.prompt.includes('This is a task now, which is all')),
          )

          const wrote = yield* answered('Where is the backoff?')
          yield* client.Send({ commandId: commandId(), threadId: wrote.threadId, body: 'Never mind.', disposition: 'after_current' })
          yield* until(store(prompts(wrote.threadId)), (rows) => rows.length === 2)
          yield* client.ShelveTask({ commandId: commandId(), taskId: wrote.id, shelf: null })
          assert.isEmpty(
            yield* store(
              sqlOf(
                (sql) =>
                  sql`SELECT id FROM user_inputs WHERE thread_id = ${wrote.threadId} AND body LIKE 'This is a task now, which is all%'`,
              ),
            ),
          )
        }),
      ),
  )

  it.live('started with start_task, becomes a task by itself as its lead installs, and is set up', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store, project } = yield* connected
        yield* store(recordSetup(project.id))
        const coordinator = { role: 'coordinator' as const, projectId: project.id, threadId: 'none', sessionId: 'none', taskId: null }
        yield* store(
          callTool(coordinator, 'start_task', { title: 'Take screenshots', description: 'Look. [lead:wait]', lead: { agent: 'codex' } }),
        )
        const card = Effect.map(client.GetBoard({ projectId: project.id }), (board) =>
          board.tasks.find((one) => one.title === 'Take screenshots'),
        )
        const task = yield* until(card, (one) => one?.threadId !== undefined)
        assert.isTrue(task?.scratch)
        const taskId = task?.taskId ?? ''
        const lead = yield* store(leadOn(project.id, taskId, task?.threadId ?? ''))
        const said = yield* store(callTool(lead, 'install_dependencies', {}))
        assert.include(said, 'it went through')
        assert.isUndefined((yield* card)?.scratch)
        const [copy] = yield* store(sqlOf((sql) => sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${taskId}`))
        assert.isTrue(existsSync(join(copy?.path ?? '', 'installed.txt')))
        // A task now, it has nothing to ask the person to press.
        assert.include(
          yield* store(callTool(lead, 'wait_for_person', { question: 'Make it a task?', make_it_a_task: true })),
          'This is a task already',
        )
      }),
    ),
  )

  it.live(
    'carries on lightly after a lost session or in-place compaction, then reads the full lead brief and sandbox once it becomes a task',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          let resumeReminder = () => {}
          const reminder = new Promise<void>((resolve) => {
            resumeReminder = resolve
          })
          // Whether the reminder's turn is under way: its prompt has reached the agent, which holds it. It is the next prompt after
          // the one that makes the aside a task (`given`, counted from then), whatever it says.
          let reminderAsked = false
          let given: number | undefined
          const { client, store, project } = yield* connectedWith({
            promptAsked: () => {
              if (given === undefined || ++given !== 2) return undefined
              reminderAsked = true
              return reminder
            },
          })
          yield* Effect.addFinalizer(() => Effect.sync(resumeReminder))
          // A note the coordinator kept: an aside reads the project's notes, as the coordinator does.
          const coordinator = { role: 'coordinator' as const, projectId: project.id, threadId: 'none', sessionId: 'none', taskId: null }
          yield* store(callTool(coordinator, 'keep_note', { note: 'Retries live in the queue package.' }))
          const taskId = `task_${randomBytes(16).toString('hex')}`
          // On an agent with a sandbox it is told of up front, as Claude Code is.
          const aside = yield* client.StartTask({
            commandId: commandId(),
            projectId: project.id,
            title: '',
            steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
            chat: true,
            taskId,
          })
          const said = (body: string, queued?: () => void) =>
            Effect.gen(function* () {
              yield* client.Send({ commandId: commandId(), threadId: aside.threadId, body, disposition: 'after_current' })
              yield* Effect.sync(() => queued?.())
              const delivered = store(
                sqlOf(
                  (sql) => sql<{ prompt: string; state: string }>`
                    SELECT d.prompt, d.state FROM turn_deliveries d JOIN turn_delivery_inputs i ON i.delivery_id = d.id
                    JOIN user_inputs u ON u.id = i.user_input_id
                    WHERE u.thread_id = ${aside.threadId} AND u.body = ${body} ORDER BY d.requested_at DESC`,
                ),
              )
              const [turn] = yield* until(delivered, (rows) => rows[0]?.state === 'completed')
              return turn?.prompt ?? ''
            })
          const SANDBOX = 'Your sandbox reaches any host without asking'
          const WORK = 'This aside is a task now'

          // Its first words go out with its light brief, the project's notes in it, but not what its sandbox lets through.
          const hi = yield* said('Where is the retry?')
          assert.include(hi, "You are an aside of this project's coordinator")
          assert.include(hi, 'Retries live in the queue package.')
          assert.notInclude(hi, SANDBOX)

          // Its session lost, a fresh one carries it on, lightly still, with its thread.
          const lost = yield* said('And the backoff? [lead:lost-once]')
          assert.match(lost, /^You are carrying on an aside of this project's coordinator.+because the session before was lost\./)
          assert.include(lost, 'The thread so far')
          assert.notInclude(lost, 'gather evidence')
          assert.isTrue(lost.endsWith('And the backoff? [lead:lost-once]'))

          // A manual compaction refreshes the aside's brief and current project records.
          const again = yield* said('Look again. [context:25/1000000]')
          assert.strictEqual(again, 'Look again. [context:25/1000000]')
          yield* client.CompactContext({ commandId: commandId(), threadId: aside.threadId })
          const afterCompact = yield* said('And now? [context:1/1000000]')
          assert.include(afterCompact, 'Current Althar records after compaction.')
          assert.include(afterCompact, "You are an aside of this project's coordinator")
          assert.notInclude(afterCompact, "When you have done the task, call Althar's finish_step tool")
          assert.notInclude(afterCompact, 'The thread so far')
          assert.notInclude(afterCompact, WORK)

          // Made a task, its next turn is told a lead's whole brief and its sandbox, but not the thread, which it has; once.
          yield* client.ShelveTask({ commandId: commandId(), taskId, shelf: null })
          given = 0
          const work = yield* said('Fix it then.')
          assert.isTrue(work.startsWith(WORK))
          assert.include(work, 'gather evidence')
          assert.include(work, SANDBOX)
          assert.notInclude(work, 'The thread so far')
          assert.isTrue(work.endsWith('Fix it then.'))
          // Delivery completes before Runs handles its end. Where the aside's step was still open as it was made a task (each
          // of its turns' ends saw the next words waiting, so none closed it), that end reminds it of its report: let the
          // reminder's turn be under way before sending again. Only queued, the reminder would go out in one turn with the
          // person's words, which ending without a report again rightly hands the task to another model. A step over
          // already reminds of nothing.
          yield* until(
            Effect.map(
              store(
                sqlOf(
                  (sql) => sql<{ state: string }>`
                    SELECT state FROM runs WHERE task_id = ${taskId} ORDER BY created_at DESC, rowid DESC LIMIT 1`,
                ),
              ),
              (rows) => [{ over: rows[0]?.state === 'succeeded', reminded: reminderAsked }],
            ),
            (rows) => rows[0]?.over === true || rows[0]?.reminded === true,
          )
          // Hold the echo agent's reminder response until the question is queued: ending it without a report
          // would correctly hand the task to another model, whose takeover brief this case isn't testing.
          const next = yield* said('And the tests?', resumeReminder)
          assert.isTrue(
            next.endsWith('And the tests?'),
            `The delivered prompt began:\n${next.slice(0, 160)}\nand ended:\n${next.slice(-800)}`,
          )
          assert.notInclude(afterCompact, WORK)
          assert.notInclude(next, SANDBOX)
          assert.notInclude(next, 'gather evidence')
          assert.notInclude(next, 'You are taking over a task')
        }),
      ),
  )

  it.live('clears whatever it stands at: one waiting on the person’s answer settles as Done, its question withdrawn', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store, project } = yield* connected
        const aside = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Which ADRs?',
          description: 'Which ADRs should it keep? [lead:wait-for-person]',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          chat: true,
        })
        const asks = () => store(sqlOf((sql) => sql<{ state: string }>`SELECT state FROM attention_requests WHERE task_id = ${aside.id}`))
        yield* until(asks(), (rows) => rows.some((row) => row.state === 'open'))
        // Done alone wouldn't settle it, as it waits on the person: cleared, it settles all the same.
        yield* client.MarkTaskDone({ commandId: commandId(), taskId: aside.id })
        const [task] = yield* store(sqlOf((sql) => sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${aside.id}`))
        assert.strictEqual(task?.state, 'done')
        assert.isTrue((yield* asks()).every((row) => row.state === 'withdrawn'))
        const card = (yield* client.GetBoard({ projectId: project.id })).tasks.find((one) => one.taskId === aside.id)
        assert.strictEqual(card?.phase, 'settled')
      }),
    ),
  )

  it.live('clears one as it is made, before its run opens it, and it never runs', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store, project } = yield* connected
        const state = (taskId: string) =>
          Effect.map(store(sqlOf((sql) => sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${taskId}`)), ([task]) => task?.state)
        const runs = (taskId: string) => store(sqlOf((sql) => sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${taskId}`))
        // Made as an aside is, a draft on Scratch, whose run hasn't opened it yet.
        const draft = yield* store(
          Effect.gen(function* () {
            const instance = yield* Instance
            const envelope = yield* Runtime.envelope('task.create', {}, undefined, instance.personId)
            const projects = yield* Projects
            return yield* projects.createTask({
              envelope,
              projectId: project.id,
              title: 'Which retry?',
              draft: true,
              plain: true,
              shelf: 'scratch',
            })
          }),
        )
        assert.strictEqual(yield* state(draft.taskId), 'draft')
        yield* client.MarkTaskDone({ commandId: commandId(), taskId: draft.taskId })
        assert.strictEqual(yield* state(draft.taskId), 'done')
        assert.strictEqual(
          (yield* client.GetBoard({ projectId: project.id })).tasks.find((one) => one.taskId === draft.taskId)?.phase,
          'settled',
        )

        // Started and cleared at once, as the person's × may land: settled, and nothing of it runs after.
        const aside = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Which file holds the retry?',
          description: 'Answer it. [lead:finish] [lead:answered]',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          chat: true,
        })
        yield* client.MarkTaskDone({ commandId: commandId(), taskId: aside.id })
        assert.strictEqual(yield* state(aside.id), 'done')
        yield* store(settle())
        assert.strictEqual(yield* state(aside.id), 'done')
        assert.isTrue((yield* runs(aside.id)).every((run) => run.state !== 'running'))
      }),
    ),
  )

  it.live('clears one whose lead is at work: its lead stops as the clear is answered, and the board says it settled', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, project } = yield* connected
        const aside = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Which retry?',
          description: 'Look into it. [lead:wait]',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          chat: true,
        })
        yield* until(client.GetThread({ threadId: aside.threadId }), (thread) => thread.session?.turnRunning === true)
        // Done alone would settle it as it stands, its lead left to end its turn: cleared, it stops, and nothing is at work on it.
        yield* client.MarkTaskDone({ commandId: commandId(), taskId: aside.id })
        assert.isNull((yield* client.GetThread({ threadId: aside.threadId })).session)
        const card = (yield* client.GetBoard({ projectId: project.id })).tasks.find((one) => one.taskId === aside.id)
        assert.strictEqual(card?.phase, 'settled')
      }),
    ),
  )

  it.live('clears an aside when a plan opens between the Done eligibility reads', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store, project } = yield* connected
        const aside = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Which retry?',
          description: 'Answer it. [lead:finish] [lead:answered]',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          chat: true,
        })
        // Its run succeeded as its lead reported, in its turn; and that turn ended, or Done lets go of an aside at work.
        yield* until(
          store(
            sqlOf(
              (sql) => sql<{ run: string | null; working: number }>`
                SELECT (SELECT state FROM runs WHERE task_id = ${aside.id}) AS run,
                  (SELECT count(*) FROM turn_deliveries WHERE thread_id = ${aside.threadId} AND state IN ('pending', 'delivered')) AS working`,
            ),
          ),
          ([row]) => row?.run === 'succeeded' && row.working === 0,
        )
        // And its lead's turn over, its files kept as it ended: Done on one still at work clears it instead.
        yield* until(
          store(
            sqlOf(
              (sql) => sql<{ n: number }>`SELECT count(*) AS n FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
              WHERE t.task_id = ${aside.id} AND d.state IN ('pending', 'delivered')`,
            ),
          ),
          (rows) => rows[0]?.n === 0,
        )
        const changes = yield* store(Changes)
        const plans = yield* store(Plans)
        const instance = yield* store(Instance)
        let reads = 0
        let opened: string | undefined
        const tasks = Context.get(
          yield* store(
            Layer.build(Layer.fresh(Tasks.layer)).pipe(
              Effect.provideService(Changes, {
                ...changes,
                nothingBuilt: (taskId) =>
                  Effect.gen(function* () {
                    if (++reads === 2)
                      opened = yield* plans.propose({
                        projectId: project.id as ProjectId,
                        taskId,
                        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
                        reason: 'A plan arrived while Done was checked.',
                        actorId: instance.personId,
                        held: true,
                      })
                    return yield* changes.nothingBuilt(taskId)
                  }),
              }),
            ),
          ),
          Tasks,
        )
        assert.isTrue(
          yield* tasks.markDone({ envelope: yield* store(Runtime.envelope('task.mark_done', {})), taskId: aside.id, clear: true }),
        )
        assert.strictEqual(reads, 2)
        const [task] = yield* store(sqlOf((sql) => sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${aside.id}`))
        const [plan] = yield* store(sqlOf((sql) => sql<{ state: string }>`SELECT state FROM task_plans WHERE id = ${opened ?? ''}`))
        assert.strictEqual(task?.state, 'done')
        assert.strictEqual(plan?.state, 'declined')
        const card = (yield* client.GetBoard({ projectId: project.id })).tasks.find((one) => one.taskId === aside.id)
        assert.strictEqual(card?.phase, 'settled')
      }),
    ),
  )
})
