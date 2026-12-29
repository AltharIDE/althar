import { randomBytes } from 'node:crypto'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { played, type Script, script } from '@althar/provider-adapters/testing'
import { until } from '@althar/testing/effect'
import { install } from '../../../../skills/tests/support'
import { assert, describe, it, vi } from '@effect/vitest'
import { Context, Deferred, Duration, Effect, Fiber, Layer, Tracer } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'

import { connection, services } from '../../../src/api/api'
import { Secrets } from '../../../src/connections/secrets'
import { Background } from '../../../src/kit/background/background'
import { answerTold, Questions } from '../../../src/policy/permissions/questions'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { PROMPT_BUDGET } from '../../../src/sessions/state'
import { addItem } from '../../../src/store/threads/threads'
import { lostLeadKey } from '../../../src/workflow/runs/lostLead'
import { Runs } from '../../../src/workflow/runs/runs'
import { Setups } from '../../../src/workspace/launches/setups'
import { Folders } from '../../../src/workspace/projects/folders'
import { fakeAgents, fakeConnectors, repository, ROOMY, settle } from '../../support/support'

/*
 * What a fresh session on a chat reads of it: a chat with no project, an aside and an artifact's own chat have light briefs,
 * which leave the thread out for a new chat. A session started on one with a conversation already, whatever ended the session
 * before, knows nothing of it, so its brief says it carries it on and holds the thread so far, once.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

/** A window's connection to a runtime on `database`, on the person's own computer, its agent playing `agent`. */
const connected = (database: string, agent: Script, more: Partial<Parameters<typeof services>[0]> = {}) =>
  Effect.gen(function* () {
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    const context = yield* Layer.build(
      services({
        database,
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: fakeAgents({ script: agent }),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        accountsRoot: mkdtempSync(join(tmpdir(), 'althar-accounts-')),
        artifactsRoot: mkdtempSync(join(tmpdir(), 'althar-artifacts-')),
        busy: { machine: ROOMY },
        checksAppear: Duration.zero,
        ownComputer: { name: 'Studio' },
        ...more,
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
    const sql = <A extends object>(query: (sql: SqlClient.SqlClient) => Effect.Effect<ReadonlyArray<A>, unknown>) =>
      store(Effect.flatMap(SqlClient.SqlClient, query))
    /** Waits until the thread has had this many turns, each over, and its step with them. */
    const answered = (threadId: string, count: number) =>
      Effect.andThen(
        until(
          sql((sql) => sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`),
          (rows) => rows.length === count && rows.every((row) => row.state !== 'pending' && row.state !== 'delivered'),
        ),
        until(
          sql(
            (sql) => sql<{ state: string }>`
              SELECT r.state FROM runs r JOIN threads t ON t.task_id = r.task_id WHERE t.id = ${threadId}`,
          ),
          (rows) => rows.every((row) => row.state === 'succeeded'),
        ),
      )
    const say = (threadId: string, body: string) => client.Send({ commandId: commandId(), threadId, body, disposition: 'after_current' })
    /**
     * Says it where no session is left, as the window does: queued, then the agent started for it, unless Althar started one
     * for what waits first, which the window takes as started too.
     */
    const sayAfresh = (threadId: string, body: string, agentId = 'codex') =>
      Effect.andThen(
        say(threadId, body),
        client.StartSession({ commandId: commandId(), threadId, agentId }).pipe(
          Effect.catchIf(
            (error) => 'code' in error && error.code?._tag === 'SessionRunning',
            () => Effect.void,
          ),
        ),
      )
    /** Says it where no session is left, and takes it back before any reads it. */
    const sayAndTakeBack = (threadId: string, body: string) =>
      Effect.gen(function* () {
        yield* say(threadId, body)
        const [item] = yield* sql(
          (sql) => sql<{ id: string }>`
            SELECT i.id FROM thread_items i JOIN user_inputs u ON u.id = i.user_input_id WHERE i.thread_id = ${threadId} AND u.body = ${body}`,
        )
        yield* client.TakeBack({ commandId: commandId(), itemId: item?.id ?? assert.fail('Not said') })
      })
    /** The thread's sessions, oldest first: each one's agent, and where it stands. */
    const sessions = (threadId: string) =>
      sql(
        (sql) => sql<{ id: string; agentId: string; state: string }>`
          SELECT id, agent_id, state FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY started_at, rowid`,
      )
    /** Long enough for a turn nobody asked for to have begun. */
    const settled = Effect.andThen(Effect.sleep(Duration.millis(500)), store(settle()))
    return { client, store, sql, settled, answered, say, sayAfresh, sayAndTakeBack, sessions }
  })
type Connected = Effect.Success<ReturnType<typeof connected>>

const database = () => join(mkdtempSync(join(tmpdir(), 'althar-profile-')), 'althar.sqlite')

const opened = ({ client, store }: Connected) =>
  Effect.gen(function* () {
    const grant = yield* store(Effect.flatMap(Folders, (folders) => folders.allow(repository())))
    return (yield* client.OpenProject({ commandId: commandId(), grant })).id
  })

const ownPlace = ({ client }: Connected) =>
  Effect.map(client.GetMachine({}), (machine) => machine.chats?.projectId ?? assert.fail('No place for chats with no project'))

const CHATS = [
  { chat: 'a chat with no project', role: 'helper', of: 'a quick chat in Althar', place: ownPlace, more: {} },
  { chat: 'an aside', role: 'lead', of: "an aside of this project's coordinator", place: opened, more: {} },
  { chat: 'an artifact’s own chat', role: 'lead', of: "an artifact's own chat", place: opened, more: { artifact: { canvasId: null } } },
] as const
type Chat = (typeof CHATS)[number]

/** A chat of this kind on `runtime`, empty as + opens one, its agent waiting for the person's first words. */
const opening = (runtime: Connected, { place, more }: Chat, agentId = 'codex') =>
  Effect.gen(function* () {
    const projectId = yield* place(runtime)
    const chat = yield* runtime.client.StartTask({
      commandId: commandId(),
      projectId,
      title: '',
      steps: [{ key: 'implement', agentId, model: null, skipped: false }],
      chat: true,
      ...more,
    })
    yield* until(runtime.client.GetThread({ threadId: chat.threadId }), (thread) => thread.session?.state === 'active')
    return { projectId, chat }
  })
const openedEmpty = (runtime: Connected, kind: Chat) => Effect.map(opening(runtime, kind), ({ chat }) => chat.threadId)

/** One opened so, with the person's first words said and answered. */
const talked = (runtime: Connected, kind: Chat, agentId = 'codex') =>
  Effect.gen(function* () {
    const { projectId, chat } = yield* opening(runtime, kind, agentId)
    yield* runtime.say(chat.threadId, 'Which herb goes on the sill?')
    yield* runtime.answered(chat.threadId, 1)
    return { projectId: projectId as ProjectId, taskId: chat.id, threadId: chat.threadId }
  })

const SKILLS = 'Althar has given you skills for this task: gardening.'

/** A store of the person's own skills, with one turned on. */
const gardening = Effect.promise(async () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-skills-store-'))
  await install(root, 'gardening', { 'SKILL.md': '---\nname: gardening\ndescription: Use when planting.\n---\nWater it.\n' })
  return { root }
})

/** Counts the reads of a whole thread for a brief's replay, by their statement (`transcriptLines`), the first `failing` of which fail. */
const replays = (failing = 0) => {
  let count = 0
  const tracer = Tracer.make({
    span: (options) => {
      const span = new Tracer.NativeSpan(options)
      const attribute = span.attribute.bind(span)
      span.attribute = (key, value) => {
        if (key === 'db.query.text' && String(value).includes('AS answered, a.state AS asked_state')) {
          count += 1
          if (count <= failing) throw new Error('The disk did not answer')
        }
        attribute(key, value)
      }
      return span
    },
  })
  return { tracer, count: () => count }
}

/** Waits until a turn of the thread stands so. */
const turnIs = ({ sql }: Connected, threadId: string, state: string) =>
  until(
    sql((sql) => sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`),
    (rows) => rows.some((row) => row.state === state),
  )

const ANSWER = { place: { values: [], words: 'By the south window' } }

/** Has the chat's agent ask the person where the thyme goes, and gives the question's call. */
const asked = (runtime: Connected, on: { readonly projectId: ProjectId; readonly taskId: string; readonly threadId: string }) =>
  Effect.gen(function* () {
    const session = (yield* runtime.sessions(on.threadId)).at(-1)
    const field = {
      id: 'place',
      header: 'Place',
      question: 'Where does the thyme go?',
      type: 'text',
      options: [],
      multiple: false,
      required: true,
    }
    yield* Effect.forkChild(
      runtime.store(
        Effect.flatMap(Questions, (questions) =>
          questions.ask({ ...on, sessionId: session?.id ?? '' }, { message: 'One question.', fields: [field] } as never),
        ),
      ),
    )
    const [call] = yield* until(
      runtime.sql((sql) => sql<{ id: string }>`SELECT id FROM attention_requests WHERE thread_id = ${on.threadId} AND state = 'open'`),
      (rows) => rows.length === 1,
    )
    return call?.id ?? assert.fail('Not asked')
  })

/** Answers it where its agent has gone, and gives what is to be told, not in the queue yet. */
const answeredOnly = (runtime: Connected, attentionId: string) =>
  runtime.store(
    Effect.gen(function* () {
      const questions = yield* Questions
      const told = yield* questions.answer({
        envelope: yield* Runtime.envelope('attention.answer_question', {}),
        attentionId,
        answers: ANSWER,
      })
      return told.told ? assert.fail('The agent that asked has gone') : told
    }),
  )

/** Takes back what a failed turn put in the queue again. */
const takenBack = ({ client, sql }: Connected, threadId: string, body: string) =>
  Effect.gen(function* () {
    const [item] = yield* until(
      sql(
        (sql) => sql<{ id: string }>`
          SELECT i.id FROM thread_items i JOIN user_inputs u ON u.id = i.user_input_id
          WHERE i.thread_id = ${threadId} AND u.body = ${body} AND u.state = 'queued'`,
      ),
      (rows) => rows.length === 1,
    )
    yield* client.TakeBack({ commandId: commandId(), itemId: item?.id ?? assert.fail('Not said') })
  })

/** Moves the chat on to another agent as Althar does by itself for a usage limit. */
const movedOn = ({ store }: Connected, threadId: string, agentId: string) =>
  store(Effect.flatMap(Sessions, (sessions) => sessions.switchAgent({ threadId, agentId, about: 'limit' })))

/** Waits until the agent was given this many turns. */
const given = (agent: Script, count: number) =>
  until(
    Effect.sync(() => agent.given.length),
    (turns) => turns === count,
  )

/** Waits until the thread has had this many turns, each over, whatever became of its step. */
const turnsOver = ({ sql }: Connected, threadId: string, count: number) =>
  until(
    sql((sql) => sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`),
    (rows) => rows.length === count && rows.every((row) => row.state !== 'pending' && row.state !== 'delivered'),
  )

/** Holds the next turn once its brief is written, before it is claimed: `Setups.told` is what its preparation asks in between. */
const heldOnce = ({ store }: Connected) =>
  Effect.gen(function* () {
    const reached = yield* Deferred.make<void>()
    const released = yield* Deferred.make<void>()
    const setups = yield* store(Setups)
    const told = setups.told.bind(setups)
    const spy = vi
      .spyOn(setups, 'told')
      .mockImplementationOnce((taskId) =>
        Effect.andThen(Effect.andThen(Deferred.succeed(reached, undefined), Deferred.await(released)), told(taskId)),
      )
    yield* Effect.addFinalizer(() => Effect.sync(() => spy.mockRestore()))
    return { reached: Deferred.await(reached), release: Deferred.succeed(released, undefined) }
  })

/** The first of an aside's prompts briefs it whole, once, as the task it is now (`Plant the mint`); the second only says its words. */
const briefedAsWorkOnce = ([first = '', second = '']: ReadonlyArray<string>, said: readonly [string, string]) => {
  assert.lengthOf(first.split('gather evidence'), 2)
  assert.include(first, 'Task: Plant the mint', 'as the task stands now')
  assert.lengthOf(first.split('Your sandbox reaches any host without asking'), 2)
  assert.lengthOf(first.split(SKILLS), 2)
  assert.isTrue(first.endsWith(said[0]))
  assert.notInclude(second, 'gather evidence')
  assert.notInclude(second, 'This aside is a task now')
  assert.isTrue(second.endsWith(said[1]))
}

/** A new chat's brief: light, with no history to speak of. */
const isNew = (prompt: string | undefined, { of }: Chat) => {
  assert.match(prompt ?? '', new RegExp(`^You are ${of}`))
  assert.notInclude(prompt, 'The thread so far')
  assert.notInclude(prompt, 'carrying on')
}

/** A brief that carries the chat on: it says so, and holds each of `said` once, the last as the turn's own words. */
const carriesOn = (prompt: string | undefined, { of }: Chat, said: ReadonlyArray<string>) => {
  assert.match(prompt ?? '', new RegExp(`^You are carrying on ${of}[^\\n]+because the session before ended\\.`))
  assert.include(prompt, 'The thread so far, oldest first:')
  for (const words of said) assert.lengthOf((prompt ?? '').split(words), 2, words)
  assert.isTrue(prompt?.endsWith(said.at(-1) ?? ''))
}

describe('a fresh session on a chat', () => {
  it.live.each(CHATS)('carries on $chat after Althar restarts, reading it once', (kind) => {
    const profile = database()
    const before = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }]] })
    const after = script({ [kind.role]: [[{ say: 'Then basil it is.' }]] })
    return Effect.gen(function* () {
      const threadId = yield* Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(profile, before)
          const { threadId } = yield* talked(runtime, kind)
          yield* runtime.say(threadId, 'And the mint?')
          yield* runtime.answered(threadId, 2)
          return threadId
        }),
      )
      played(before)
      isNew(before.given[0]?.prompt, kind)
      yield* Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(profile, after)
          yield* runtime.sayAfresh(threadId, 'Go with the first one.')
          yield* runtime.answered(threadId, 3)
        }),
      )
      played(after)
      carriesOn(after.given[0]?.prompt, kind, [
        'Which herb goes on the sill?',
        'Basil likes the sun.',
        'And the mint?',
        'Mint prefers shade.',
        'Go with the first one.',
      ])
    })
  })

  it.live.each(CHATS)('carries on $chat the person stopped, on another agent too', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }], [{ say: 'Yes.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.sayAfresh(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.sayAfresh(threadId, 'Both, then?', 'claude-code')
        yield* runtime.answered(threadId, 3)
        played(agent)
        const said = ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?']
        carriesOn(agent.given[1]?.prompt, kind, said)
        carriesOn(agent.given[2]?.prompt, kind, [...said, 'Mint prefers shade.', 'Both, then?'])
        const agents = (yield* runtime.sessions(threadId)).map((session) => session.agentId)
        assert.deepStrictEqual(agents, ['codex', 'codex', 'claude-code'])
      }),
    )
  })

  it.live.each(CHATS)('carries on $chat whose session was let go when idle', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        const [first] = yield* runtime.sessions(threadId)
        const letGo = Effect.flatMap(Sessions, (sessions) => sessions.retireIdle(threadId, first?.id ?? ''))
        yield* until(runtime.store(letGo), (gone) => gone)
        assert.deepStrictEqual(
          (yield* runtime.sessions(threadId)).map((session) => session.state),
          ['completed'],
        )
        yield* runtime.sayAfresh(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        played(agent)
        assert.lengthOf(yield* runtime.sessions(threadId), 2)
        carriesOn(agent.given[1]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
      }),
    )
  })

  it.live.each(CHATS)('waits for the person’s words on $chat started again with nothing said, then reads it once', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }], [{ say: 'Unasked.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        // As picking another agent or model does once the last has stopped: nothing waits in the queue.
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        assert.lengthOf(agent.given, 1, 'nothing asked, nothing done')
        assert.deepStrictEqual(
          (yield* runtime.sessions(threadId)).map((session) => [session.agentId, session.state]),
          [
            ['codex', 'completed'],
            ['claude-code', 'active'],
          ],
        )
        yield* runtime.say(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        yield* runtime.settled
        assert.lengthOf(agent.given, 2)
        carriesOn(agent.given[1]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
        assert.notInclude(agent.given[1]?.prompt, 'Start on the task.')
      }),
    )
  })

  it.live.each(CHATS)('still waits for the person’s words on $chat where the agent that waits is switched for another', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }], [{ say: 'Unasked.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent, { skills: yield* gardening })
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        // As picking an agent does where a session is held: once back to the first, and once more, with nothing said between.
        for (const agentId of ['codex', 'claude-code']) {
          yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId })
          yield* runtime.settled
          assert.lengthOf(agent.given, 1, 'nothing asked, nothing done')
        }
        assert.deepStrictEqual(
          (yield* runtime.sessions(threadId)).map((session) => [session.agentId, session.state]),
          [
            ['codex', 'completed'],
            ['claude-code', 'superseded'],
            ['codex', 'superseded'],
            ['claude-code', 'active'],
          ],
        )
        yield* runtime.say(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        yield* runtime.settled
        assert.lengthOf(agent.given, 2)
        carriesOn(agent.given[1]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
        assert.lengthOf(agent.given[1]?.prompt.split(SKILLS) ?? [], 2)
      }),
    )
  })

  it.live.each(CHATS)('goes on at once with what is said as the agent that waits on $chat is switched for another', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'codex', body: 'And the mint?' })
        yield* runtime.answered(threadId, 2)
        played(agent)
        carriesOn(agent.given[1]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
      }),
    )
  })

  it.live.each(CHATS)('asks once for what $chat was asked, where the agent that waits is switched before it is tried again', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ fail: 'signed-out' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* until(
          runtime.sql((sql) => sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`),
          (rows) => rows.some((row) => row.state === 'failed'),
        )
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'codex' })
        yield* runtime.settled
        assert.lengthOf(agent.given, 2, 'picking another agent asks for nothing')
        yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
        yield* until(
          Effect.sync(() => agent.given.length),
          (turns) => turns === 3,
        )
        played(agent)
        carriesOn(agent.given[2]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
      }),
    )
  })

  it.live.each(CHATS)('waits for the person’s words on $chat where the agent that waited has gone as another is switched to', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }], [{ say: 'Unasked.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        // The window still shows the agent that waits as it sends the switch, but its session is over by then.
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'codex' })
        yield* runtime.settled
        assert.lengthOf(agent.given, 1, 'nothing asked, nothing done')
        yield* runtime.say(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        yield* runtime.settled
        assert.lengthOf(agent.given, 2)
        carriesOn(agent.given[1]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
      }),
    )
  })

  it.live.each(CHATS)('reads the thread of $chat once, as its first turn is made, and not while its agent waits', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }]] })
    const reads = replays()
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'codex' })
        yield* runtime.settled
        assert.strictEqual(reads.count(), 0, 'nothing is read for an agent that waits')
        yield* runtime.say(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        played(agent)
        carriesOn(agent.given[1]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
        assert.strictEqual(reads.count(), 1)
      }),
    ).pipe(Effect.provideService(Tracer.Tracer, reads.tracer))
  })

  it.live.each(CHATS)('waits for the person’s words on $chat where an agent that is done is switched for another', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }], [{ say: 'Unasked.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        // The person picks another, and then Althar moves the chat on for a usage limit: neither asks for anything.
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        assert.lengthOf(agent.given, 1, 'the person’s pick asks for nothing')
        yield* runtime.store(Effect.flatMap(Sessions, (sessions) => sessions.switchAgent({ threadId, agentId: 'codex', about: 'limit' })))
        yield* runtime.settled
        assert.lengthOf(agent.given, 1, 'nor does Althar’s')
        yield* runtime.say(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        yield* runtime.settled
        assert.lengthOf(agent.given, 2)
        carriesOn(agent.given[1]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
      }),
    )
  })

  it.live.each(CHATS)('goes on at once with the turn on $chat that a switch to another agent cut short', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ steered: 'takes' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'delivered')
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* given(agent, 3)
        assert.lengthOf((agent.given[2]?.prompt ?? '').split('And the mint?'), 2)
        assert.isTrue(agent.given[2]?.prompt.endsWith('Carry on with the task from where it stands.'))
      }),
    )
  })

  it.live.each(CHATS)('goes on at once with the turn on $chat that failed, where its agent is switched for another', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ fail: 'signed-out' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'failed')
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* given(agent, 3)
        assert.lengthOf((agent.given[2]?.prompt ?? '').split('And the mint?'), 2)
      }),
    )
  })

  it.live.each(CHATS)('waits for the person’s words on $chat where they stopped the turn before switching its agent', (kind) => {
    const agent = script({
      [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ steered: 'takes' }], [{ say: 'Thyme, then.' }], [{ say: 'Unasked.' }]],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'delivered')
        yield* runtime.client.Interrupt({ commandId: commandId(), threadId })
        yield* turnIs(runtime, threadId, 'interrupted')
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        assert.lengthOf(agent.given, 2, 'what they stopped stays stopped')
        yield* runtime.say(threadId, 'Never mind, thyme?')
        yield* given(agent, 3)
        carriesOn(agent.given[2]?.prompt, kind, ['Basil likes the sun.', 'And the mint?', 'Never mind, thyme?'])
      }),
    )
  })

  it.live('waits for the person’s words where a chat’s agent crashed again and another is picked', () => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ fail: 'gone' }], [{ say: 'Yes.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { projectId, threadId } = yield* talked(runtime, kind)
        // Started again by Althar a moment ago already, so it doesn't start it again by itself, nor set aside what it was asked.
        yield* runtime.store(
          addItem({ projectId, threadId }, 'notice', {
            source: 'runtime',
            severity: 'info',
            title: 'Started again after its agent stopped on its own.',
            startedAgain: lostLeadKey(threadId),
          }),
        )
        yield* runtime.say(threadId, 'And the mint?')
        yield* until(runtime.sessions(threadId), (rows) => rows.every((row) => row.state !== 'active' && row.state !== 'starting'))
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        assert.lengthOf(agent.given, 2, 'the pick asks for nothing: Try again does')
        yield* runtime.say(threadId, 'Both, then?')
        yield* given(agent, 3)
        carriesOn(agent.given[2]?.prompt, kind, ['Basil likes the sun.', 'And the mint?', 'Both, then?'])
      }),
    )
  })

  it.live('gives the agent picked what a crashed one was asked, where Althar has set it aside for the person', () => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ fail: 'gone' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        // Althar starts the agent again by itself, which waits: what the person said is theirs to send on.
        yield* until(runtime.sessions(threadId), (rows) => rows.length === 2 && rows[1]?.state === 'active')
        yield* runtime.settled
        assert.lengthOf(agent.given, 2)
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* given(agent, 3)
        yield* runtime.settled
        assert.lengthOf(agent.given, 3)
        carriesOn(agent.given[2]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
      }),
    )
  })

  it.live.each(CHATS)('asks once for what $chat was asked, where its new agent is out of usage and another takes over', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ fail: 'usage-limit' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.sayAfresh(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'failed')
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* given(agent, 3)
        yield* runtime.settled
        assert.lengthOf(agent.given, 3)
        assert.lengthOf((agent.given[2]?.prompt ?? '').split('And the mint?'), 2)
      }),
    )
  })

  it.live.each(CHATS)('waits on $chat where what its failed turn was asked is taken back before its agent is switched', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ fail: 'service' }], [{ say: 'Thyme, then.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'failed')
        yield* takenBack(runtime, threadId, 'And the mint?')
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        assert.lengthOf(agent.given, 2, 'nothing asked is left')
        yield* runtime.say(threadId, 'And the thyme?')
        yield* given(agent, 3)
        carriesOn(agent.given[2]?.prompt, kind, ['Basil likes the sun.', 'And the thyme?'])
        assert.notInclude(agent.given[2]?.prompt, 'And the mint?')
      }),
    )
  })

  it.live.each(CHATS)('leaves stopped what the person stopped on $chat, where a compaction after it is cut short by a switch', (kind) => {
    const agent = script({
      [kind.role]: [
        [{ say: 'Basil likes the sun.' }],
        [{ steered: 'takes' }],
        // The compaction, still under way as the switch comes.
        [{ steered: 'takes' }],
        [{ say: 'Thyme, then.' }],
        [{ say: 'Unasked.' }],
      ],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'delivered')
        yield* runtime.client.Interrupt({ commandId: commandId(), threadId })
        yield* turnIs(runtime, threadId, 'interrupted')
        yield* runtime.client.CompactContext({ commandId: commandId(), threadId })
        yield* turnIs(runtime, threadId, 'delivered')
        assert.strictEqual(agent.given[2]?.prompt, '/compact')
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        assert.lengthOf(agent.given, 3, 'what they stopped stays stopped')
        yield* runtime.say(threadId, 'Never mind, thyme?')
        yield* given(agent, 4)
        carriesOn(agent.given[3]?.prompt, kind, ['Basil likes the sun.', 'And the mint?', 'Never mind, thyme?'])
      }),
    )
  })

  describe.each([
    { how: 'its session stopped after', at: 'after' },
    { how: 'its session stopped at once', at: 'once' },
    { how: 'in a release that kept only the thread’s line of it', at: 'before' },
  ])('tried again with the turn the person interrupted still its last, $how', ({ at }) => {
    it.live.each(CHATS)('waits for the person’s words on $chat', (kind) => {
      const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ steered: 'takes' }], [{ say: 'Thyme, then.' }]] })
      return Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(database(), agent)
          const { threadId } = yield* talked(runtime, kind)
          yield* runtime.say(threadId, 'And the mint?')
          yield* turnIs(runtime, threadId, 'delivered')
          yield* runtime.client.Interrupt({ commandId: commandId(), threadId })
          if (at !== 'once') yield* turnIs(runtime, threadId, 'interrupted')
          yield* runtime.client.StopSession({ commandId: commandId(), threadId })
          yield* turnIs(runtime, threadId, 'interrupted')
          yield* runtime.settled
          if (at === 'before')
            yield* runtime.sql(
              (sql) => sql`UPDATE record_events SET payload = json_remove(payload, '$.stoppedBy') WHERE type = 'turn_delivery.interrupted'`,
            )
          // The turn's end says whose stop it was by itself: the line after it may not have been written.
          else
            yield* runtime.sql(
              (sql) => sql`DELETE FROM thread_items WHERE thread_id = ${threadId} AND content ->> '$.role' = 'interrupted'`,
            )
          yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
          yield* runtime.settled
          assert.lengthOf(agent.given, 2, 'what they stopped stays stopped')
          yield* runtime.say(threadId, 'Never mind, thyme?')
          yield* given(agent, 3)
          carriesOn(agent.given[2]?.prompt, kind, ['Basil likes the sun.', 'And the mint?', 'Never mind, thyme?'])
        }),
      )
    })
  })

  it.live('waits for the person’s words where the agent they interrupted didn’t stop until its session was, and is tried again', () => {
    const [, kind] = CHATS
    const agent = script({ lead: [[{ say: 'Basil likes the sun.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent, { stopGrace: Duration.millis(300) })
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint? [lead:wedge-once]')
        yield* turnIs(runtime, threadId, 'delivered')
        yield* runtime.client.Interrupt({ commandId: commandId(), threadId })
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* turnIs(runtime, threadId, 'interrupted')
        agent.lead.push([{ say: 'Thyme, then.' }])
        yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
        yield* runtime.settled
        assert.lengthOf(agent.given, 1, 'what they stopped stays stopped')
        yield* runtime.say(threadId, 'Never mind, thyme?')
        yield* given(agent, 2)
        carriesOn(agent.given[1]?.prompt, kind, ['Basil likes the sun.', 'And the mint?', 'Never mind, thyme?'])
      }),
    )
  })

  it.live.each(CHATS)('goes on with the turn on $chat that Althar interrupted, where it is tried again', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ steered: 'takes' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'delivered')
        yield* runtime.store(Effect.flatMap(Sessions, (sessions) => sessions.interrupt(threadId, 'connection')))
        yield* turnIs(runtime, threadId, 'interrupted')
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
        yield* given(agent, 3)
        assert.lengthOf((agent.given[2]?.prompt ?? '').split('And the mint?'), 2)
      }),
    )
  })

  it.live.each(CHATS)('sends what was said on $chat by itself, where the first read of its thread failed', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }]] })
    const reads = replays(1)
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent, { skills: yield* gardening })
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        yield* runtime.say(threadId, 'And the mint?')
        yield* given(agent, 2)
        yield* runtime.answered(threadId, 2)
        yield* runtime.settled
        played(agent)
        carriesOn(agent.given[1]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
        assert.lengthOf(agent.given[1]?.prompt.split(SKILLS) ?? [], 2)
        assert.strictEqual(reads.count(), 2, 'read again once, after the read that failed')
      }),
    ).pipe(Effect.provideService(Tracer.Tracer, reads.tracer))
  })

  it.live.each(CHATS)('leaves stopped what the person stopped on $chat, where a compaction after it is stopped and tried again', (kind) => {
    const agent = script({
      [kind.role]: [
        [{ say: 'Basil likes the sun.' }],
        [{ steered: 'takes' }],
        // The compaction, still under way as its session is stopped.
        [{ steered: 'takes' }],
        [{ say: 'Thyme, then.' }],
        [{ say: 'Unasked.' }],
      ],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'delivered')
        yield* runtime.client.Interrupt({ commandId: commandId(), threadId })
        yield* turnIs(runtime, threadId, 'interrupted')
        yield* runtime.client.CompactContext({ commandId: commandId(), threadId })
        yield* turnIs(runtime, threadId, 'delivered')
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
        yield* runtime.settled
        assert.lengthOf(agent.given, 3, 'what they stopped stays stopped')
        yield* runtime.say(threadId, 'Never mind, thyme?')
        yield* given(agent, 4)
        carriesOn(agent.given[3]?.prompt, kind, ['Basil likes the sun.', 'And the mint?', 'Never mind, thyme?'])
      }),
    )
  })

  it.live.each(CHATS)('only compacts again on $chat, where a compaction failed as its agent waits and is tried again', (kind) => {
    const agent = script({
      [kind.role]: [
        [{ say: 'Basil likes the sun.' }],
        [{ fail: 'signed-out' }],
        [{ say: 'Compacted.' }],
        [{ say: 'Mint prefers shade.' }],
        [{ say: 'Unasked.' }],
      ],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.client.CompactContext({ commandId: commandId(), threadId })
        yield* turnIs(runtime, threadId, 'failed')
        yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
        yield* given(agent, 3)
        yield* runtime.settled
        assert.deepStrictEqual(
          agent.given.slice(1).map((turn) => turn.prompt),
          ['/compact', '/compact'],
        )
        yield* runtime.say(threadId, 'And the mint?')
        yield* given(agent, 4)
        carriesOn(agent.given[3]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
      }),
    )
  })

  it.live('says once in the chat that its history can’t be read, where that lasts, and still sends what waits once it can', () => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }]] })
    const reads = replays(4)
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        const told = runtime.sql(
          (sql) => sql<{ title: string }>`
            SELECT json_extract(content, '$.title') AS title FROM thread_items
            WHERE thread_id = ${threadId} AND kind = 'notice' AND content LIKE '%history%'`,
        )
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.sayAfresh(threadId, 'And the mint?')
        yield* until(Effect.sync(reads.count), (count) => count === 2)
        assert.lengthOf(yield* told, 0, 'one that passes is not worth a word')
        yield* until(told, (rows) => rows.length === 1)
        assert.lengthOf(agent.given, 1)
        yield* given(agent, 2)
        yield* runtime.answered(threadId, 2)
        assert.strictEqual(reads.count(), 5)
        assert.lengthOf(yield* told, 1)
        carriesOn(agent.given[1]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
      }),
    ).pipe(Effect.provideService(Tracer.Tracer, reads.tracer))
  })

  describe.each([
    { how: 'its session stopped', replaced: false },
    { how: 'another agent waiting already', replaced: true },
  ])('tried again after its failed request was taken back, $how', ({ replaced }) => {
    it.live.each(CHATS)('waits for the person’s words on $chat', (kind) => {
      const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ fail: 'service' }], [{ say: 'Thyme, then.' }]] })
      return Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(database(), agent)
          const { threadId } = yield* talked(runtime, kind)
          yield* runtime.say(threadId, 'And the mint?')
          yield* turnIs(runtime, threadId, 'failed')
          yield* takenBack(runtime, threadId, 'And the mint?')
          yield* runtime.client.StopSession({ commandId: commandId(), threadId })
          if (replaced) yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
          yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
          yield* runtime.settled
          assert.lengthOf(agent.given, 2, 'nothing asked is left to try')
          yield* runtime.say(threadId, 'And the thyme?')
          yield* given(agent, 3)
          carriesOn(agent.given[2]?.prompt, kind, ['Basil likes the sun.', 'And the thyme?'])
          assert.notInclude(agent.given[2]?.prompt, 'And the mint?')
        }),
      )
    })
  })

  describe.each([
    { how: 'tried again', next: 'try' },
    { how: 'started again', next: 'start' },
    { how: 'switched for another agent and tried again', next: 'switch' },
  ])('whose first request failed and was taken back, $how', ({ next }) => {
    it.live.each(CHATS)('waits for the person’s words on $chat, a new chat still', (kind) => {
      const agent = script({ [kind.role]: [[{ fail: 'service' }], [{ say: 'Thyme, then.' }]] })
      return Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(database(), agent)
          const threadId = yield* openedEmpty(runtime, kind)
          yield* runtime.say(threadId, 'And the mint?')
          yield* turnIs(runtime, threadId, 'failed')
          yield* takenBack(runtime, threadId, 'And the mint?')
          if (next === 'switch') yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
          else yield* runtime.client.StopSession({ commandId: commandId(), threadId })
          if (next === 'start') yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'codex' })
          else yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
          yield* runtime.settled
          assert.lengthOf(agent.given, 1, 'nothing asked is left to try')
          yield* runtime.say(threadId, 'And the thyme?')
          yield* given(agent, 2)
          isNew(agent.given[1]?.prompt, kind)
          assert.isTrue(agent.given[1]?.prompt.endsWith('And the thyme?'))
          assert.notInclude(agent.given[1]?.prompt, 'And the mint?')
        }),
      )
    })
  })

  it.live.each(CHATS)('waits on $chat where Althar’s own switch finds its agent stopped and its request taken back', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ fail: 'service' }], [{ say: 'Thyme, then.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'failed')
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* takenBack(runtime, threadId, 'And the mint?')
        // As a usage limit's does, which looked for another agent while the person did both.
        yield* movedOn(runtime, threadId, 'claude-code')
        yield* runtime.settled
        assert.lengthOf(agent.given, 2, 'nothing asked is left')
        yield* runtime.say(threadId, 'And the thyme?')
        yield* given(agent, 3)
        carriesOn(agent.given[2]?.prompt, kind, ['Basil likes the sun.', 'And the thyme?'])
      }),
    )
  })

  it.live.each(CHATS)('goes on with the turn on $chat that failed, where Althar’s own switch finds its agent gone', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ fail: 'signed-out' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'failed')
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* movedOn(runtime, threadId, 'claude-code')
        yield* given(agent, 3)
        assert.lengthOf((agent.given[2]?.prompt ?? '').split('And the mint?'), 2)
      }),
    )
  })

  describe.each([
    { how: 'its agent is switched', after: 'switch' },
    { how: 'it is tried again once stopped', after: 'try' },
  ])('with a goal blocked as its round failed, where $how', ({ after }) => {
    it.live.each(CHATS)('leaves the goal to be resumed on $chat, and starts nothing', (kind) => {
      const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ fail: 'signed-out' }], [{ say: 'Thyme, then.' }]] })
      return Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(database(), agent)
          const { threadId } = yield* talked(runtime, kind)
          yield* runtime.client.SetThreadGoal({
            commandId: commandId(),
            threadId,
            control: { action: 'set', objective: 'Plan the whole sill' },
          })
          yield* until(
            runtime.sql((sql) => sql<{ status: string }>`SELECT status FROM thread_goals WHERE thread_id = ${threadId}`),
            ([goal]) => goal?.status === 'blocked',
          )
          assert.lengthOf(agent.given, 2)
          if (after === 'try') {
            yield* runtime.client.StopSession({ commandId: commandId(), threadId })
            yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
          } else yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
          yield* runtime.settled
          assert.lengthOf(agent.given, 2, 'the goal asks for itself, once resumed')
          yield* runtime.say(threadId, 'And the thyme?')
          yield* given(agent, 3)
          assert.lengthOf((agent.given[2]?.prompt ?? '').split('And the thyme?'), 2)
        }),
      )
    })
  })

  it.live('waits for the person’s words where they take back a chat’s failed request as Try again starts its agent', () => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ fail: 'signed-out' }], [{ say: 'Thyme, then.' }]] })
    let starting = Promise.resolve()
    let started = () => {}
    return Effect.scoped(
      Effect.gen(function* () {
        const agents = fakeAgents({ script: agent, beforeNewSession: () => starting })
        const runtime = yield* connected(database(), agent, { agents })
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'failed')
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        starting = new Promise((resolve) => (started = resolve))
        const trying = yield* Effect.forkChild(runtime.client.TryAgain({ commandId: commandId(), threadId }))
        yield* takenBack(runtime, threadId, 'And the mint?')
        started()
        yield* Fiber.join(trying)
        yield* runtime.settled
        assert.lengthOf(agent.given, 2, 'nothing asked is left to try')
        yield* runtime.say(threadId, 'And the thyme?')
        yield* given(agent, 3)
        carriesOn(agent.given[2]?.prompt, kind, ['Basil likes the sun.', 'And the thyme?'])
      }),
    )
  })

  it.live(
    'waits for the person’s words where they undid a request that failed on the agent it was handed to as well, and try again',
    () => {
      const kind = CHATS[2]
      const agent = script({
        lead: [[{ say: 'Basil likes the sun.' }], [{ fail: 'signed-out' }], [{ fail: 'signed-out' }], [{ say: 'Thyme, then.' }]],
      })
      return Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(database(), agent)
          const { threadId } = yield* talked(runtime, kind)
          yield* runtime.say(threadId, 'And the mint?')
          yield* turnIs(runtime, threadId, 'failed')
          yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
          yield* given(agent, 3)
          yield* until(
            runtime.sql((sql) => sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`),
            (rows) => rows.filter((row) => row.state === 'failed').length === 2,
          )
          yield* runtime.settled
          const [asked] = yield* runtime.sql(
            (sql) => sql<{ id: string }>`
            SELECT i.id FROM thread_items i JOIN user_inputs u ON u.id = i.user_input_id WHERE i.thread_id = ${threadId} AND u.body = 'And the mint?'`,
          )
          yield* runtime.client.UndoTurn({ commandId: commandId(), itemId: asked?.id ?? assert.fail('Not said') })
          yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
          yield* runtime.settled
          assert.lengthOf(agent.given, 3, 'nothing asked is left to try')
          yield* runtime.say(threadId, 'And the thyme?')
          yield* given(agent, 4)
          carriesOn(agent.given[3]?.prompt, kind, ['Basil likes the sun.', 'And the thyme?'])
          assert.notInclude(agent.given[3]?.prompt, 'And the mint?')
        }),
      )
    },
  )

  it.live.each(CHATS)('gives the answer to a question once on $chat, where the agent that asked was stopped', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'The sill it is.' }], [{ say: 'Yes.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { projectId, taskId, threadId } = yield* talked(runtime, kind)
        const attentionId = yield* asked(runtime, { projectId, taskId, threadId })
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.AnswerQuestion({
          commandId: commandId(),
          attentionId,
          answers: ANSWER,
        })
        yield* runtime.answered(threadId, 2)
        const first = agent.given[1]?.prompt
        carriesOn(first, kind, ['Basil likes the sun.', 'By the south window'])
        assert.include(first, 'asked the person] Where does the thyme go?')
        assert.notInclude(first, '[person answered]')

        // Told, it is the thread's own to say to the next.
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.sayAfresh(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 3)
        played(agent)
        carriesOn(agent.given[2]?.prompt, kind, ['[person answered] Where does the thyme go? By the south window', 'And the mint?'])
      }),
    )
  })

  it.live.each(CHATS)('gives an answer once on $chat, where another message’s turn begins before the answer is in the queue', (kind) => {
    const agent = script({
      [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Yes.' }], [{ say: 'The sill it is.' }], [{ say: 'Sage too.' }]],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const on = yield* talked(runtime, kind)
        const { threadId } = on
        const attentionId = yield* asked(runtime, on)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        const told = yield* answeredOnly(runtime, attentionId)
        yield* runtime.sayAfresh(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        carriesOn(agent.given[1]?.prompt, kind, ['Where does the thyme go?', 'And the mint?'])
        assert.notInclude(agent.given[1]?.prompt, 'By the south window')

        yield* runtime.store(
          Effect.gen(function* () {
            const runs = yield* Runs
            yield* runs
              .answered({
                envelope: yield* Runtime.envelope('thread.send', {}),
                threadId,
                body: told.body,
                answers: attentionId,
              })
              .pipe(Effect.ensuring(answerTold(attentionId)))
          }),
        )
        yield* runtime.answered(threadId, 3)
        assert.lengthOf((agent.given[2]?.prompt ?? '').split('By the south window'), 2)

        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.sayAfresh(threadId, 'And the sage?')
        yield* runtime.answered(threadId, 4)
        played(agent)
        carriesOn(agent.given[3]?.prompt, kind, ['[person answered] Where does the thyme go? By the south window', 'And the sage?'])
      }),
    )
  })

  it.live('gives an earlier answer in the thread while a later one in the same words waits in the queue', () => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ say: 'The sill it is.' }], [{ say: 'There too.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const on = yield* talked(runtime, kind)
        for (const turn of [2, 3]) {
          const attentionId = yield* asked(runtime, on)
          yield* runtime.client.StopSession({ commandId: commandId(), threadId: on.threadId })
          yield* runtime.client.AnswerQuestion({ commandId: commandId(), attentionId, answers: ANSWER })
          yield* runtime.answered(on.threadId, turn)
        }
        played(agent)
        const prompt = agent.given[2]?.prompt ?? ''
        assert.lengthOf(prompt.split('asked the person] Where does the thyme go?'), 3, 'asked twice')
        assert.lengthOf(prompt.split('[person answered] Where does the thyme go? By the south window'), 2, 'the first, told already')
        assert.lengthOf(prompt.split('By the south window'), 3, 'and the second, from the queue')
      }),
    )
  })

  it.live('gives an answer once where the turn it began fails, and is tried again', () => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ fail: 'signed-out' }], [{ say: 'The sill it is.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const on = yield* talked(runtime, kind)
        const { threadId } = on
        const attentionId = yield* asked(runtime, on)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.AnswerQuestion({ commandId: commandId(), attentionId, answers: ANSWER })
        yield* turnIs(runtime, threadId, 'failed')
        yield* runtime.settled
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
        yield* given(agent, 3)
        yield* runtime.settled
        played(agent)
        for (const { prompt } of agent.given.slice(1)) {
          carriesOn(prompt, kind, ['Basil likes the sun.', 'By the south window'])
          assert.notInclude(prompt, '[person answered]')
        }
      }),
    )
  })

  it.live.each([
    { what: 'in the queue as an earlier release left it', queued: true },
    { what: 'not in the queue yet as Althar stopped', queued: false },
  ])('gives an answer once after a restart, $what', ({ queued }) => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ say: 'Yes.' }]] })
    const file = database()
    return Effect.gen(function* () {
      const threadId = yield* Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(file, agent)
          const on = yield* talked(runtime, kind)
          const attentionId = yield* asked(runtime, on)
          yield* runtime.client.StopSession({ commandId: commandId(), threadId: on.threadId })
          const told = yield* answeredOnly(runtime, attentionId)
          if (queued) {
            // The release before kept neither that an answer is on its way nor which message tells it.
            yield* runtime.sql(
              (sql) => sql`UPDATE attention_requests SET payload = json_remove(payload, '$.telling', '$.toldAs') WHERE id = ${attentionId}`,
            )
            yield* runtime.store(
              Effect.gen(function* () {
                const sessions = yield* Sessions
                yield* sessions.send({
                  envelope: yield* Runtime.envelope('thread.send', { threadId: on.threadId, answered: attentionId }),
                  threadId: on.threadId,
                  body: told.body,
                  quiet: true,
                })
              }),
            )
          }
          return on.threadId
        }),
      )
      yield* Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(file, agent)
          yield* runtime.sayAfresh(threadId, 'And the mint?')
          yield* runtime.answered(threadId, 2)
          yield* runtime.settled
          played(agent)
          const prompt = agent.given[1]?.prompt ?? ''
          assert.lengthOf(agent.given, 2)
          assert.lengthOf(prompt.split('By the south window'), 2)
          assert.strictEqual(prompt.includes('[person answered]'), !queued)
        }),
      )
    })
  })

  it.live('keeps one retry of a chat’s history at a time, however many messages come while it can’t be read', () => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ say: 'All three.' }]] })
    const reads = replays(3)
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        const said = ['And the mint?', 'And the thyme?', 'And the sage?']
        for (const [index, words] of said.entries()) {
          yield* runtime.say(threadId, words)
          yield* until(Effect.sync(reads.count), (count) => count > index)
        }
        const retries = yield* runtime.store(Effect.flatMap(Background, (background) => background.running))
        assert.isAtMost(retries.filter((work) => work.name === 'Sessions.briefAgain').length, 1)
        yield* given(agent, 2)
        for (const words of said) assert.lengthOf((agent.given[1]?.prompt ?? '').split(words), 2)
      }),
    ).pipe(Effect.provideService(Tracer.Tracer, reads.tracer))
  })

  it.live.each(CHATS)('names the skills it was given to the agent that carries on $chat', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent, { skills: yield* gardening })
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.sayAfresh(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        played(agent)
        for (const { prompt } of agent.given) assert.lengthOf(prompt.split(SKILLS), 2)
        carriesOn(agent.given[1]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
      }),
    )
  })

  it.live('tells the agent that carries on an artifact’s own chat, on the board, what its sandbox lets through', () => {
    const [, , kind] = CHATS
    const agent = script({ lead: [[{ say: 'Basil likes the sun.' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent, { skills: yield* gardening })
        const { taskId, threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.ShelveTask({ commandId: commandId(), taskId, shelf: null })
        yield* runtime.sayAfresh(threadId, 'And the mint?', 'claude-code')
        yield* runtime.answered(threadId, 2)
        played(agent)
        const prompt = agent.given[1]?.prompt ?? ''
        assert.lengthOf(prompt.split('Your sandbox reaches any host without asking'), 2)
        assert.lengthOf(prompt.split(SKILLS), 2)
        carriesOn(prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
      }),
    )
  })

  it.live.each([
    { session: 'the session that carries it on', talkedBefore: true },
    { session: 'its first session', talkedBefore: false },
  ])('briefs an aside once as the task it was made before the first turn of $session', ({ talkedBefore }) => {
    const [, kind] = CHATS
    const agent = script({
      lead: [...(talkedBefore ? [[{ say: 'Basil likes the sun.' }]] : []), [{ say: 'Mint prefers shade.' }], [{ say: 'Thyme too.' }]],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent, { skills: yield* gardening })
        const { client } = runtime
        const { chat } = yield* opening(runtime, kind, 'claude-code')
        const { id: taskId, threadId } = chat
        const before = talkedBefore ? 1 : 0
        if (talkedBefore) {
          yield* runtime.say(threadId, 'Which herb goes on the sill?')
          yield* runtime.answered(threadId, 1)
          yield* client.StopSession({ commandId: commandId(), threadId })
          yield* client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        }
        yield* runtime.settled
        assert.lengthOf(agent.given, before, 'its agent waits')
        yield* client.ShelveTask({ commandId: commandId(), taskId, shelf: null })
        yield* client.RenameTask({ commandId: commandId(), taskId, title: 'Plant the mint' })
        yield* runtime.say(threadId, 'And the mint?')
        yield* given(agent, before + 1)
        yield* turnsOver(runtime, threadId, before + 1)
        yield* runtime.say(threadId, 'And the thyme?')
        yield* given(agent, before + 2)
        const prompts = agent.given.slice(before).map(({ prompt }) => prompt)
        briefedAsWorkOnce(prompts, ['And the mint?', 'And the thyme?'])
        if (talkedBefore) assert.lengthOf((prompts[0] ?? '').split('Basil likes the sun.'), 2)
      }),
    )
  })

  it.live('briefs an aside once as a task where it is made one while its first turn is being prepared', () => {
    const [, kind] = CHATS
    const agent = script({ lead: [[{ say: 'Mint prefers shade.' }], [{ say: 'Thyme too.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent, { skills: yield* gardening })
        const { id: taskId, threadId } = (yield* opening(runtime, kind, 'claude-code')).chat
        const preparing = yield* heldOnce(runtime)
        yield* runtime.say(threadId, 'And the mint?')
        yield* preparing.reached
        yield* runtime.client.ShelveTask({ commandId: commandId(), taskId, shelf: null })
        yield* runtime.client.RenameTask({ commandId: commandId(), taskId, title: 'Plant the mint' })
        yield* preparing.release
        yield* given(agent, 1)
        yield* turnsOver(runtime, threadId, 1)
        yield* runtime.say(threadId, 'And the thyme?')
        yield* given(agent, 2)
        briefedAsWorkOnce(
          agent.given.map(({ prompt }) => prompt),
          ['And the mint?', 'And the thyme?'],
        )
      }),
    )
  })

  it.live('briefs an aside made a task once, where what its first turn was prepared for is taken back', () => {
    const [, kind] = CHATS
    const agent = script({ lead: [[{ say: 'Thyme likes the sun.' }], [{ say: 'Sage too.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent, { skills: yield* gardening })
        const { id: taskId, threadId } = (yield* opening(runtime, kind, 'claude-code')).chat
        yield* runtime.client.ShelveTask({ commandId: commandId(), taskId, shelf: null })
        yield* runtime.client.RenameTask({ commandId: commandId(), taskId, title: 'Plant the mint' })
        const preparing = yield* heldOnce(runtime)
        yield* runtime.say(threadId, 'And the mint?')
        yield* preparing.reached
        yield* takenBack(runtime, threadId, 'And the mint?')
        yield* preparing.release
        yield* runtime.settled
        assert.lengthOf(agent.given, 0, 'nothing is left to ask')
        yield* runtime.say(threadId, 'And the thyme?')
        yield* given(agent, 1)
        yield* turnsOver(runtime, threadId, 1)
        yield* runtime.say(threadId, 'And the sage?')
        yield* given(agent, 2)
        assert.notInclude(agent.given[0]?.prompt, 'And the mint?')
        briefedAsWorkOnce(
          agent.given.map(({ prompt }) => prompt),
          ['And the thyme?', 'And the sage?'],
        )
      }),
    )
  })

  it.live('waits for no place among the agents at work with an artifact’s own chat, on the board, started again with nothing said', () => {
    const [, , kind] = CHATS
    const agent = script({ lead: [[{ say: 'Basil likes the sun.' }], [{ steered: 'takes' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { projectId, taskId, threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        // Off Scratch, its turns wait for a place as a task's do, and another task's lead at work has the only one.
        yield* runtime.client.ShelveTask({ commandId: commandId(), taskId, shelf: null })
        yield* runtime.client.SetAgentsAtOnce({ commandId: commandId(), count: 1 })
        yield* runtime.client.StartTask({
          commandId: commandId(),
          projectId,
          title: 'Sow the thyme',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        })
        yield* until(
          Effect.sync(() => agent.given.length),
          (turns) => turns === 2,
        )
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        assert.deepStrictEqual(
          yield* runtime.sql((sql) => sql<{ waits: string | null }>`SELECT waits_for_place AS waits FROM threads WHERE id = ${threadId}`),
          [{ waits: null }],
          'it has nothing to do yet',
        )
      }),
    )
  })

  it.live('goes on at once with what an aside was started for, where its turn failed and is tried again', () => {
    const [, kind] = CHATS
    const agent = script({
      lead: [[{ say: 'Looking at the sill.' }, { uses: 'Read sill.md' }, { fail: 'service' }], [{ say: 'Basil likes the sun.' }]],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const chat = yield* runtime.client.StartTask({
          commandId: commandId(),
          projectId: yield* opened(runtime),
          title: 'Herbs',
          description: 'Which herb goes on the sill?',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          chat: true,
        })
        yield* until(
          runtime.sql((sql) => sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${chat.threadId}`),
          (rows) => rows.some((row) => row.state === 'failed'),
        )
        yield* runtime.client.StopSession({ commandId: commandId(), threadId: chat.threadId })
        // Nothing waits in the queue, as what it was asked is in its brief: the press is what asks for it.
        yield* runtime.client.TryAgain({ commandId: commandId(), threadId: chat.threadId })
        yield* until(
          Effect.sync(() => agent.given.length),
          (turns) => turns === 2,
        )
        played(agent)
        const prompt = agent.given[1]?.prompt ?? ''
        assert.match(prompt, new RegExp(`^You are carrying on ${kind.of}`))
        assert.include(prompt, 'Looking at the sill.')
        assert.isTrue(prompt.endsWith('Start on the task.'))
        assert.lengthOf(yield* runtime.sessions(chat.threadId), 2)
      }),
    )
  })

  it.live(
    'goes on at once with what an aside was started for, where its turn failed before it said anything and it is started again',
    () => {
      const [, kind] = CHATS
      const agent = script({ lead: [[{ fail: 'service' }], [{ say: 'Basil likes the sun.' }]] })
      return Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(database(), agent)
          const { threadId } = yield* runtime.client.StartTask({
            commandId: commandId(),
            projectId: yield* opened(runtime),
            title: 'Herbs',
            description: 'Which herb goes on the sill?',
            steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
            chat: true,
          })
          yield* turnIs(runtime, threadId, 'failed')
          yield* runtime.client.StopSession({ commandId: commandId(), threadId })
          yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'codex' })
          yield* given(agent, 2)
          isNew(agent.given[1]?.prompt, kind)
          assert.include(agent.given[1]?.prompt, 'Which herb goes on the sill?')
          // Done, it isn't asked again.
          yield* turnIs(runtime, threadId, 'completed')
          yield* runtime.client.StopSession({ commandId: commandId(), threadId })
          yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'codex' })
          yield* runtime.settled
          assert.lengthOf(agent.given, 2)
        }),
      )
    },
  )

  describe('opened with a request', () => {
    /** A chat of this kind started with its request in its brief, nothing said in it. */
    const requested = (runtime: Connected, { place, more }: Chat) =>
      Effect.gen(function* () {
        const { threadId } = yield* runtime.client.StartTask({
          commandId: commandId(),
          projectId: yield* place(runtime),
          title: 'Herbs',
          description: 'Which herb goes on the sill?',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          chat: true,
          ...more,
        })
        return threadId
      })
    const startedAgain = ({ client }: Connected, threadId: string, agentId = 'codex') =>
      Effect.andThen(
        client.StopSession({ commandId: commandId(), threadId }),
        client.StartSession({ commandId: commandId(), threadId, agentId }),
      )

    describe.each(['codex', 'claude-code'])('and started again on %s, where its turn failed part way', (agentId) => {
      it.live.each(CHATS)('goes on with it at once on $chat', (kind) => {
        const agent = script({
          [kind.role]: [
            [{ say: 'Looking at the light first.' }, { fail: 'service' }],
            [{ say: 'Basil likes the sun.' }],
            [{ say: 'Mint prefers shade.' }],
          ],
        })
        return Effect.scoped(
          Effect.gen(function* () {
            const runtime = yield* connected(database(), agent)
            const threadId = yield* requested(runtime, kind)
            yield* turnIs(runtime, threadId, 'failed')
            yield* startedAgain(runtime, threadId, agentId)
            yield* given(agent, 2)
            const prompt = agent.given[1]?.prompt ?? ''
            assert.match(prompt, new RegExp(`^You are carrying on ${kind.of}`))
            assert.include(prompt, 'Which herb goes on the sill?')
            assert.lengthOf(prompt.split('Looking at the light first.'), 2)
            // Done, it isn't asked again.
            yield* turnIs(runtime, threadId, 'completed')
            yield* startedAgain(runtime, threadId)
            yield* runtime.settled
            assert.lengthOf(agent.given, 2)
            yield* runtime.say(threadId, 'And the mint?')
            yield* given(agent, 3)
            carriesOn(agent.given[2]?.prompt, kind, ['Looking at the light first.', 'Basil likes the sun.', 'And the mint?'])
          }),
        )
      })
    })

    it.live.each(CHATS)('waits on $chat once it is done, where a later request failed and was taken back', (kind) => {
      const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ fail: 'service' }], [{ say: 'Unasked.' }]] })
      return Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(database(), agent)
          const threadId = yield* requested(runtime, kind)
          yield* turnIs(runtime, threadId, 'completed')
          yield* runtime.say(threadId, 'And the mint?')
          yield* turnIs(runtime, threadId, 'failed')
          yield* takenBack(runtime, threadId, 'And the mint?')
          yield* startedAgain(runtime, threadId)
          yield* runtime.settled
          assert.lengthOf(agent.given, 2)
        }),
      )
    })

    it.live.each(CHATS)('waits on $chat where the person stopped it part way', (kind) => {
      const agent = script({
        [kind.role]: [[{ say: 'Looking at the light first.' }, { steered: 'takes' }], [{ say: 'Unasked.' }]],
      })
      return Effect.scoped(
        Effect.gen(function* () {
          const runtime = yield* connected(database(), agent)
          const threadId = yield* requested(runtime, kind)
          yield* turnIs(runtime, threadId, 'delivered')
          yield* runtime.client.Interrupt({ commandId: commandId(), threadId })
          yield* turnIs(runtime, threadId, 'interrupted')
          yield* startedAgain(runtime, threadId)
          yield* runtime.settled
          assert.lengthOf(agent.given, 1)
        }),
      )
    })
  })

  it.live('goes on at once with what an aside was handed on with, where another agent waits as that failed turn is tried again', () => {
    const [, kind] = CHATS
    const agent = script({
      lead: [
        [{ say: 'Basil likes the sun.' }],
        [{ steered: 'takes' }],
        // Handed on with the mint left undone: only its brief asks for it.
        [{ say: 'Looking at the sill.' }, { uses: 'Read sill.md' }, { fail: 'service' }],
        [{ say: 'Mint prefers shade.' }],
      ],
    })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* turnIs(runtime, threadId, 'delivered')
        yield* runtime.client.SwitchAgent({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* turnIs(runtime, threadId, 'failed')
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'codex' })
        yield* runtime.settled
        assert.lengthOf(agent.given, 3, 'picking another agent asks for nothing')
        // The session that waits already is the one the press sets going.
        yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
        yield* given(agent, 4)
        played(agent)
        const prompt = agent.given[3]?.prompt ?? ''
        assert.match(prompt, new RegExp(`^You are carrying on ${kind.of}`))
        assert.include(prompt, 'Looking at the sill.')
        assert.isTrue(prompt.endsWith('Start on the task.'))
        assert.lengthOf(yield* runtime.sessions(threadId), 3)
      }),
    )
  })

  it.live.each(CHATS)('asks once for what $chat was asked, where another agent waits as its failed turn is tried again', (kind) => {
    const agent = script({ [kind.role]: [[{ say: 'Basil likes the sun.' }], [{ fail: 'signed-out' }], [{ say: 'Mint prefers shade.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* until(
          runtime.sql((sql) => sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`),
          (rows) => rows.some((row) => row.state === 'failed'),
        )
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.client.StartSession({ commandId: commandId(), threadId, agentId: 'claude-code' })
        yield* runtime.settled
        assert.lengthOf(agent.given, 2, 'picking another agent asks for nothing')
        // Its brief was written with the message as one read already: the press puts it back in the queue.
        yield* runtime.client.TryAgain({ commandId: commandId(), threadId })
        yield* until(
          Effect.sync(() => agent.given.length),
          (turns) => turns === 3,
        )
        played(agent)
        carriesOn(agent.given[2]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
        assert.lengthOf(yield* runtime.sessions(threadId), 2)
      }),
    )
  })

  it.live('carries on a chat whose agent crashed', () => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ fail: 'gone' }], [{ say: 'Yes.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.say(threadId, 'And the mint?')
        yield* until(
          runtime.sql((sql) => sql<{ state: string }>`SELECT state FROM provider_sessions WHERE thread_id = ${threadId}`),
          (rows) => rows.every((row) => row.state !== 'active' && row.state !== 'starting'),
        )
        yield* runtime.sayAfresh(threadId, 'Both, then?')
        yield* runtime.answered(threadId, 3)
        played(agent)
        carriesOn(agent.given[2]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?', 'Both, then?'])
      }),
    )
  })

  it.live('leaves out what the person undid, and is a new chat where they undid all of it', () => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ say: 'Yes.' }], [{ say: 'Hello.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { projectId, threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        const undo = runtime.sql((sql) => sql`UPDATE thread_items SET undone_at = created_at WHERE thread_id = ${threadId}`)
        yield* undo
        yield* runtime.store(addItem({ projectId, threadId }, 'agent_message', { text: 'Thyme is hardy.' }))
        yield* runtime.sayAfresh(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        carriesOn(agent.given[1]?.prompt, kind, ['Thyme is hardy.', 'And the mint?'])
        assert.notInclude(agent.given[1]?.prompt, 'Basil likes the sun.')

        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* undo
        yield* runtime.sayAfresh(threadId, 'Hi again')
        yield* runtime.answered(threadId, 3)
        played(agent)
        isNew(agent.given[2]?.prompt, kind)
      }),
    )
  })

  it.live('leaves out what the person took back, and is a new chat where nothing else was said', () => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ say: 'Yes.' }], [{ say: 'Hello.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.sayAndTakeBack(threadId, 'Is thyme hardy?')
        // One a later message took the place of reads the same.
        yield* runtime.sayAndTakeBack(threadId, 'Is sage?')
        yield* runtime.sql(
          (sql) => sql`UPDATE user_inputs SET state = 'superseded',
              superseded_by_input_id = (SELECT id FROM user_inputs WHERE thread_id = ${threadId} AND body = 'Is thyme hardy?')
            WHERE thread_id = ${threadId} AND body = 'Is sage?'`,
        )
        yield* runtime.sayAfresh(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        carriesOn(agent.given[1]?.prompt, kind, ['Which herb goes on the sill?', 'Basil likes the sun.', 'And the mint?'])
        assert.notInclude(agent.given[1]?.prompt, 'Is thyme hardy?')
        assert.notInclude(agent.given[1]?.prompt, 'Is sage?')

        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.sql(
          (sql) => sql`UPDATE thread_items SET undone_at = created_at WHERE thread_id = ${threadId}
            AND (user_input_id IS NULL OR user_input_id NOT IN (SELECT id FROM user_inputs WHERE state IN ('withdrawn', 'superseded')))`,
        )
        yield* runtime.sayAfresh(threadId, 'Hi again')
        yield* runtime.answered(threadId, 3)
        played(agent)
        isNew(agent.given[2]?.prompt, kind)
        assert.notInclude(agent.given[2]?.prompt, 'Is thyme hardy?')
        assert.notInclude(agent.given[2]?.prompt, 'Is sage?')
      }),
    )
  })

  it.live('holds a long chat to the prompt’s budget, its latest words kept', () => {
    const [kind] = CHATS
    const agent = script({ helper: [[{ say: 'Basil likes the sun.' }], [{ say: 'Yes.' }]] })
    return Effect.scoped(
      Effect.gen(function* () {
        const runtime = yield* connected(database(), agent)
        const { projectId, threadId } = yield* talked(runtime, kind)
        yield* runtime.client.StopSession({ commandId: commandId(), threadId })
        yield* runtime.store(
          Effect.forEach(
            Array.from({ length: 20 }, (_, at) => at),
            (at) => addItem({ projectId, threadId }, 'agent_message', { text: `Herb ${at}. ${'leaf '.repeat(1_000)}` }),
          ),
        )
        yield* runtime.sayAfresh(threadId, 'And the mint?')
        yield* runtime.answered(threadId, 2)
        played(agent)
        const prompt = agent.given[1]?.prompt ?? ''
        assert.match(prompt, /The thread so far, oldest first \(the \d+ earliest items are left out\):/)
        assert.include(prompt, 'Herb 19.')
        assert.notInclude(prompt, 'Basil likes the sun.')
        const brief = agent.given[0]?.prompt.length ?? 0
        assert.isBelow(prompt.length, PROMPT_BUDGET + brief + 1_000)
      }),
    )
  })
})
