// @vitest-environment node
import { mkdtempSync, realpathSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import {
  API_VERSION,
  apiLayer,
  type ApiHandlers,
  type ClientIdentity,
  type ConnectionInfo,
  BACKGROUND,
  LANE_HEADER,
  THREAD_ITEMS_AT_ONCE,
  ClientAuthority,
  Api,
  ApiError,
  type DomMessagePort,
  emitterPort,
  serverProtocol,
  type WatchEvent,
} from '@althar/contracts'
import { startHost } from '@althar/runtime/host'
import { Effect, Exit, Layer, Scope, Stream } from 'effect'
import { RpcServer } from 'effect/rpc'
import { afterEach, describe, expect, it } from 'vitest'
import { waitFor } from '@althar/testing'

import { connect, messageOf, newCommandId, receivePort, refusedHere } from '../../../src/renderer/data/client'
import { fakeAgents } from '../../../src/runtime/fakeAgents'
import { items } from '../../fixtures'
import { repository } from '../../repository'

/*
 * The window's client against the real runtime, over a message channel as
 * the app has it, with the fake agent leading; and against a stand-in
 * runtime, for what the real one can't be made to do on cue.
 */

const scopes: Array<Scope.Closeable> = []
afterEach(async () => {
  for (const scope of scopes.splice(0)) await Effect.runPromise(Scope.close(scope, Exit.void))
})

/** Runs a server on its own fiber, as the runtime does for each window, until the test ends. */
const serving = async (server: Layer.Layer<never>) => {
  const scope = await Effect.runPromise(Scope.make())
  scopes.push(scope)
  await Effect.runPromise(Effect.forkIn(Layer.launch(server), scope))
}

/** A stand-in runtime's handlers: the calls given, and for every other call, one that dies, as nothing here makes it. */
const handling = (given: Partial<ApiHandlers>): ApiHandlers =>
  new Proxy(given, {
    get: (target, tag) =>
      typeof tag === 'string' && Api.requests.has(tag) && !(tag in target) ? () => Effect.die('unused') : Reflect.get(target, tag),
  }) as ApiHandlers

/** The window's client of a stand-in runtime with the calls given: this computer's own, or with `identity`, a home's. */
const standIn = async (given: Partial<ApiHandlers>, identity?: ClientIdentity) => {
  const channel = new MessageChannel()
  await serving(
    RpcServer.layer(Api).pipe(
      Layer.provide(Layer.succeed(ClientAuthority, (effect) => effect)),
      Layer.provide(apiLayer(Effect.succeed(handling(given)))),
      Layer.provide(serverProtocol(emitterPort(channel.port1 as never, (data) => data))),
    ),
  )
  return connect(channel.port2 as unknown as DomMessagePort, identity)
}

const connected = async () => {
  const channel = new MessageChannel()
  const scope = await Effect.runPromise(Scope.make())
  scopes.push(scope)
  const host = await Effect.runPromise(
    Scope.provide(
      startHost({
        database: ':memory:',
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: fakeAgents,
      }),
      scope,
    ),
  )
  await Effect.runPromise(
    Effect.forkIn(
      host.serve(
        emitterPort(channel.port1 as never, (data) => data),
        'window',
      ),
      scope,
    ),
  )
  const client = await connect(channel.port2 as unknown as DomMessagePort)
  /** A folder the person chose, as the main process allows it. */
  const grant = (path: string) => Effect.runPromise(host.allowFolder(path))
  return { client, grant }
}

describe('the client', () => {
  it('opens a project by its grant, starts a task, talks to its lead, and hears what changes', async () => {
    const { client, grant } = await connected()
    expect((await client.status()).agents.map((agent) => [agent.name, agent.signIn])).toEqual([
      ['Claude Code', 'signed_in'],
      ['Codex', 'signed_in'],
    ])
    expect((await client.status({ recheck: true })).agents).toHaveLength(2)
    const project = await client.openProject({ grant: await grant(repository()) })
    const listed = await client.listProjects()
    expect(listed.projects).toHaveLength(1)
    const events: Array<WatchEvent> = []
    const unwatch = client.watch((event) => events.push(event), listed.positions)

    const task = await client.createTask({ projectId: project.id, title: 'Say hello' })
    expect((await client.listTasks({ projectId: project.id })).tasks.map((each) => each.title)).toEqual(['Say hello'])
    // Found by a word begun, in its project and across every one.
    expect((await client.searchTasks({ projectId: project.id, text: 'hel' })).tasks.map((each) => each.title)).toEqual(['Say hello'])
    expect((await client.searchTasks({ text: 'goodbye' })).tasks).toEqual([])
    await client.startSession({ threadId: task.threadId, agentId: 'claude-code' })
    await waitFor(
      () => client.getThread({ threadId: task.threadId }),
      (thread) => thread.session?.turnRunning === false && thread.items.length > 0,
    )
    await client.send({ threadId: task.threadId, body: 'hello', disposition: 'after_current' })
    const thread = await waitFor(
      () => client.getThread({ threadId: task.threadId }),
      (snapshot) => snapshot.items.some((item) => 'text' in item.content && item.content.text === 'Hello'),
    )
    expect(thread.session?.agentName).toBe('Claude Code')
    const reply = thread.items.at(-1)
    expect(await client.getThreadItem({ threadId: task.threadId, itemId: reply?.id ?? '' })).toEqual(reply)
    await waitFor(
      async () => events,
      (seen) => seen.some((event) => event._tag === 'Changed' && event.threadId === task.threadId),
    )
    expect(events.some((event) => event._tag === 'Streaming' && event.threadId === task.threadId)).toBe(true)

    await client.setModel({ threadId: task.threadId, model: 'large' })
    await client.setEffort({ threadId: task.threadId, effort: 'high' })
    const offered = await waitFor(
      () => client.getModels(),
      (agents) => agents.some((agent) => agent.agentId === 'claude-code' && agent.model === 'large' && agent.effort === 'high'),
    )
    expect(offered.find((agent) => agent.agentId === 'claude-code')).toMatchObject({ model: 'large', effort: 'high' })
    await client.interrupt({ threadId: task.threadId })
    await client.switchAgent({ threadId: task.threadId, agentId: 'codex', model: 'small', effort: 'low' })
    // Stopped as a task: every agent on it stops, and nothing is left to stop.
    await client.stopTask({ taskId: task.id })
    expect((await client.getThread({ threadId: task.threadId, limit: 0 })).session).toBeNull()
    await client.renameTask({ taskId: task.id, title: 'A better title' })
    expect((await client.getThread({ threadId: task.threadId, limit: 0 })).task.title).toBe('A better title')
    await client.abandonTask({ taskId: task.id })
    expect((await client.getThread({ threadId: task.threadId, limit: 0 })).task.actions).toEqual(['reopen'])
    await client.reopenTask({ taskId: task.id })
    expect((await client.getThread({ threadId: task.threadId, limit: 0 })).task.actions).toEqual(['abandon'])
    unwatch()
    await client.close()
  })

  it('reads a folder, opens the repositories kept in it, and names a pull request by its address', async () => {
    const { client, grant } = await connected()
    // The native call, which on Windows expands a short name (RUNNER~1) as git gives it whole.
    const folder = realpathSync.native(mkdtempSync(join(tmpdir(), 'althar-folder-')))
    const root = repository(folder)
    const chosen = await grant(folder)
    const reading = await client.readFolder({ grant: chosen })
    expect([reading.kind, reading.repositories.map((found) => found.path)]).toEqual(['folder', [root]])
    const project = await client.openProject({ grant: chosen, name: 'Kestrel', repositories: [{ grant: chosen, path: root }] })
    expect([project.name, project.repositories]).toEqual(['Kestrel', ['kestrel']])
    // Each action on a pull request can name which; a task without one hears there's none.
    const task = await client.createTask({ projectId: project.id, title: 'Nothing' })
    const elsewhere = 'https://github.com/kestrel/web/pull/4'
    await expect(client.markReady({ taskId: task.id, url: elsewhere })).rejects.toThrow()
    await expect(client.push({ taskId: task.id, head: 'abc', url: elsewhere })).rejects.toThrow()
    await expect(client.merge({ taskId: task.id, head: 'abc', url: elsewhere })).rejects.toThrow()
    await client.close()
  })

  it('asks the coordinator for a task, holds, changes and starts its plan, and starts one the person planned', async () => {
    const { client, grant } = await connected()
    const project = await client.openProject({ grant: await grant(repository()) })
    const coordinator = await client.getCoordinator({ projectId: project.id })
    expect(coordinator.suggested?.agentId).toBe('claude-code')
    await client.send({ threadId: coordinator.threadId, body: 'Add a retry. [coordinator:plan]', disposition: 'after_current' })
    const planned = await waitFor(
      () => client.getCoordinator({ projectId: project.id, limit: 50 }),
      // Its plan, not only its card: the card is there from when the task is drafted, before its plan comes.
      (snapshot) => snapshot.items.some((item) => item.kind === 'task' && item.content.plan != null),
    )
    const card = planned.items.find((item) => item.kind === 'task')
    const planId = card?.kind === 'task' ? (card.content.plan?.id ?? '') : ''
    await client.holdPlan({ planId })
    await client.changePlan({ planId, steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }] })
    const held = await client.getThreadItem({ threadId: coordinator.threadId, itemId: card?.id ?? '' })
    expect(held?.kind === 'task' && [held.content.phase, held.content.plan?.steps.map((step) => step.agentId)]).toEqual(['held', ['codex']])
    await client.startPlan({ planId })
    await waitFor(
      () => client.getThreadItem({ threadId: coordinator.threadId, itemId: card?.id ?? '' }),
      (item) => item?.kind === 'task' && item.content.phase === 'running',
    )

    const task = await client.startTask({
      projectId: project.id,
      title: 'Tidy the README',
      steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
    })
    expect(task.title).toBe('Tidy the README')
    await client.close()
  })

  it('rejects with what went wrong, in words', async () => {
    const { client } = await connected()
    const failure = await client.openProject({ grant: 'grant_nobody_gave' }).catch((error: unknown) => error)
    expect(failure).toBeInstanceOf(ApiError)
    expect(messageOf(failure)).toBe("That folder isn't there any more.")
    await expect(client.answer({ attentionId: 'nothing', decision: 'allow' })).rejects.toBeInstanceOf(ApiError)
    expect(messageOf(await client.openChange({ taskId: 'task_none' }).catch((error: unknown) => error))).toBe(
      "That task isn't there any more.",
    )
    await client.close()
  })

  it('asks what connecting starts from, and is told what it can’t do, in words', async () => {
    const { client } = await connected()
    const guide = await client.getConnectGuide({ service: 'linear' })
    expect([guide.places, guide.clis, guide.tokenPages.map((page) => page.product)]).toEqual([[], [], ['linear']])
    expect(await client.findServer({ service: 'jira', webUrl: 'not a host' })).toMatchObject({ product: null, reason: 'invalid' })
    // gh's sign-in goes nowhere but over HTTPS to an instance Althar knows.
    expect(messageOf(await client.connectCli({ product: 'github', webUrl: 'http://github.com' }).catch((error: unknown) => error))).toBe(
      "Althar only gives gh's sign-in to a server it knows, over HTTPS. http://github.com isn't one.",
    )
    // A connection to sign in again, or to check, that isn't there.
    await Promise.all(
      [
        client.connectCli({ product: 'github', webUrl: 'https://github.com', connectionId: 'conn_gone' }),
        client.startSignIn({ product: 'github', webUrl: 'https://github.com', connectionId: 'conn_gone' }),
        client.checkConnection({ connectionId: 'conn_gone' }),
        client.connectToken({ product: 'linear', token: 'lin_api_x', connectionId: 'conn_gone' }),
      ].map((call) => expect(call).rejects.toBeInstanceOf(ApiError)),
    )
    await expect(client.startSignIn({ product: 'trello' })).rejects.toBeInstanceOf(ApiError)
    await client.close()
  })

  it('tries a command once more, under the same id, when the runtime gave no answer; and watches again from the last change', async () => {
    const commands: Array<string> = []
    const home = `home_${'1'.repeat(32)}`
    const watches: Array<number | undefined> = []
    const refuse = (): Effect.Effect<never, ApiError> =>
      Effect.fail(new ApiError({ reason: 'NoSession', message: 'No agent is working on this task.' }))
    const client = await standIn({
      // The first try gets no answer the client can read; the second works.
      StartSession: ({ commandId }) => {
        commands.push(commandId)
        return commands.length === 1 ? Effect.die('lost on the way') : Effect.succeed('s1')
      },
      // A refusal is an answer: it isn't tried again.
      Interrupt: ({ commandId }) => {
        commands.push(commandId)
        return refuse()
      },
      // Each watch hears the home's log's next change, and ends.
      WatchFrom: ({ positions }) => {
        const at = positions.logs.find((place) => place.log === home)?.sequence
        watches.push(at)
        return Stream.make({
          _tag: 'Changed' as const,
          cursor: (at ?? 0) + 5,
          log: home,
          sequence: (at ?? 0) + 1,
          checkpoint: '2'.repeat(32),
          aggregateType: 'task',
          aggregateId: 't1',
          projectId: null,
          threadId: 'th1',
        })
      },
    })

    // Made from the contract, as `interrupt` is written by hand: tried again alike.
    expect(await client.startSession({ threadId: 'th1', agentId: 'codex' })).toBe('s1')
    expect(commands).toHaveLength(2)
    expect(commands[0]).toBe(commands[1])
    await expect(client.interrupt({ threadId: 'th1' })).rejects.toBeInstanceOf(ApiError)
    expect(commands).toHaveLength(3)

    const heard: Array<WatchEvent> = []
    // Each time it starts listening, at first and again once it broke, it says so.
    let listening = 0
    const unwatch = client.watch(
      (event) => heard.push(event),
      { homeId: home, logs: [{ log: home, sequence: 10, checkpoint: '1'.repeat(32) }] },
      () => {
        listening += 1
      },
    )
    await waitFor(
      async () => [watches.length, listening],
      ([seen, said]) => (seen ?? 0) >= 2 && (said ?? 0) >= 2,
    )
    unwatch()
    expect(watches.slice(0, 2)).toEqual([10, 11])
    expect(heard[0]?._tag === 'Changed' && heard[0].sequence).toBe(11)
    await client.close()
  })

  it('reads where each log stands afresh when the runtime refuses the watch whole, reads everything again, and goes on from there', async () => {
    const home = `home_${'1'.repeat(32)}`
    const fresh = { homeId: home, logs: [{ log: home, sequence: 20, checkpoint: '2'.repeat(32) }] }
    const watches: Array<number | undefined> = []
    const said: Array<string> = []
    const client = await standIn({
      GetConnectionInfo: () =>
        Effect.sync(() => {
          said.push('read')
          return {
            identity: { homeId: home, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'window' as const },
            hostDeviceId: `dev_${'3'.repeat(32)}`,
            apiVersion: API_VERSION,
            appVersion: 'fixture',
            positions: fresh,
          }
        }),
      // Places of a store replaced under the window are refused whole; the home's own go on.
      WatchFrom: ({ positions }) => {
        const at = positions.logs.find((place) => place.log === home)?.sequence
        watches.push(at)
        return at === 20 ? Stream.never : Stream.fail(new ApiError({ reason: 'SnapshotRequired', message: 'Read again.' }))
      },
    })
    const unwatch = client.watch(
      () => {},
      { homeId: home, logs: [{ log: home, sequence: 10, checkpoint: '1'.repeat(32) }] },
      undefined,
      () => said.push('reset'),
    )
    await waitFor(
      async () => watches.length,
      (seen) => seen >= 2,
    )
    unwatch()
    // Where each log stands is read before everything is, so a change between is heard.
    expect([watches.slice(0, 2), said]).toEqual([
      [10, 20],
      ['read', 'reset'],
    ])
    await client.close()
  })

  it('makes a call nothing here writes as the contract has it: a query settles, a command goes under an id of its own', async () => {
    const stopped: Array<string> = []
    const left: Array<ReadonlyArray<string>> = []
    const client = await standIn({
      ListProjects: () => Effect.succeed({ projects: [], cursor: 0 }),
      LeftHome: (payload) => {
        left.push(Object.keys(payload))
        return Effect.void
      },
      ListEditors: () => Effect.succeed([{ id: 'code', name: 'Visual Studio Code' }]),
      GetLoad: () => Effect.fail(new ApiError({ reason: 'NoLoad', message: 'This computer didn’t say how hard it works.' })),
      // No answer the client can read the first time: tried once more, under the same id.
      StopSession: ({ commandId, threadId }) => {
        stopped.push(`${threadId} ${commandId}`)
        return stopped.length === 1 ? Effect.die('lost on the way') : Effect.void
      },
    })
    expect(await client.listEditors()).toEqual([{ id: 'code', name: 'Visual Studio Code' }])
    // The runtime's own refusal, not Effect's wrapper around it.
    const refused = await client.getLoad().catch((error: unknown) => error)
    expect(refused).toBeInstanceOf(ApiError)
    expect(messageOf(refused)).toBe('This computer didn’t say how hard it works.')
    await client.stopSession({ threadId: 'th1' })
    expect(stopped).toHaveLength(2)
    expect(stopped[0]).toMatch(/^th1 cmd_[0-9a-f]{32}$/)
    expect(stopped[1]).toBe(stopped[0])
    // A call that takes nothing is given nothing, whatever it is called with: a click's event, say, which can't be sent.
    const click = { type: 'click', preventDefault: () => undefined }
    const given = client as unknown as Record<'listProjects' | 'leftHome', (event: unknown) => Promise<unknown>>
    expect(await given.listProjects(click)).toEqual({ projects: [], cursor: 0 })
    await given.leftHome(click)
    expect(left).toEqual([['commandId']])
    // What the window never calls isn't its client's: what a worker serves, a picture main reads, a pairing, a stream.
    expect(
      ['readWorkerFile', 'readLaunchPreview', 'readPicture', 'issueDevicePairing', 'watchAttention', 'watchFrom'].filter(
        (name) => name in client,
      ),
    ).toEqual([])
    await client.close()
  })

  it('refuses on a home a call made from the contract that its connection may not make, before it goes', async () => {
    const identity: ClientIdentity = {
      homeId: `home_${'1'.repeat(32)}`,
      actorId: `act_${'2'.repeat(32)}`,
      deviceId: `dev_${'3'.repeat(32)}`,
      role: 'socket',
    }
    const info: ConnectionInfo = {
      identity,
      hostDeviceId: identity.deviceId,
      apiVersion: API_VERSION,
      appVersion: 'fixture',
      positions: { homeId: identity.homeId, logs: [{ log: identity.homeId, sequence: 0, checkpoint: null }] },
    }
    const machine = { system: 'Ubuntu 24.04.1 LTS', cores: 8, memory: 32 * 1024 ** 3, disk: null, git: '2.43.0' }
    const heard: Array<string> = []
    const answering = (says: ConnectionInfo) =>
      standIn(
        {
          GetConnectionInfo: () => Effect.succeed(says),
          GetMachine: () =>
            Effect.sync(() => {
              heard.push('GetMachine')
              return machine
            }),
          ListEditors: () =>
            Effect.sync(() => {
              heard.push('ListEditors')
              return []
            }),
        },
        identity,
      )
    // What this app's contract lets a socket make, where the home doesn't say.
    const home = await answering(info)
    await expect(home.listEditors()).rejects.toMatchObject({ reason: 'HomeKeeps', detail: 'ListEditors' })
    expect((await home.getMachine()).cores).toBe(8)
    await home.close()
    // What the home says, where it does: one this app's contract lets a socket make that it doesn't list, it is too old for.
    const saying = await answering({ ...info, calls: ['ListEditors'] })
    await expect(saying.getMachine()).rejects.toMatchObject({ reason: 'HomeLacks', detail: 'GetMachine' })
    expect(await saying.listEditors()).toEqual([])
    await saying.close()
    expect(heard).toEqual(['GetMachine', 'ListEditors'])
  })
})

describe('the client’s calls', () => {
  /** A stand-in runtime that keeps what each call was sent, and answers it as the runtime would. */
  const recording = async (moreAnswers: Readonly<Record<string, unknown>> = {}) => {
    const channel = new MessageChannel()
    const sent: Array<readonly [string, unknown]> = []
    /** Which lane each call came in: behind, or none. */
    const lanes: Array<readonly [string, string | undefined]> = []
    const automation = {
      id: 'auto1',
      projectId: 'p1',
      name: 'Morning review',
      prompt: 'Review the new pull requests.',
      schedule: { every: 'week' as const, days: [1, 2, 3, 4, 5] as const, at: '09:00' },
      work: 'review' as const,
      state: 'on' as const,
      pausedBy: null,
      pauseReason: null,
      nextAt: '2026-10-22T09:00:00.000Z',
      latest: [],
    }
    const definition = {
      name: 'Morning review',
      prompt: 'Review the new pull requests.',
      schedule: { every: 'week' as const, days: [1, 2, 3, 4, 5] as const, at: '09:00' },
      zone: 'Europe/London',
      lead: { agentId: 'claude-code', model: null, effort: null },
      work: { kind: 'review' as const },
      allowEverything: true,
      minutes: 45,
      late: 'once' as const,
    }
    const answers: Record<string, unknown> = {
      GetAutomations: { cursor: 4, automations: [automation], allPaused: false },
      GetAutomation: { cursor: 4, automation: { ...automation, definition, postsReviews: false, runs: [], allPaused: false } },
      MakeAutomation: { automationId: 'auto2' },
      ...moreAnswers,
    }
    // Every call it is sent is answered here: the ones a test uses by what they were sent, the rest never. A stream's
    // answer is the stream, made for what it was sent.
    const handlers = new Proxy(
      {},
      {
        get:
          (_target, tag: string) =>
          (payload: unknown, options?: { readonly headers?: Readonly<Record<string, string | undefined>> }): unknown => {
            sent.push([tag, payload])
            lanes.push([tag, options?.headers?.[LANE_HEADER]])
            const answer = answers[tag]
            if (typeof answer === 'function') return (answer as (payload: unknown) => unknown)(payload)
            return tag in answers ? Effect.succeed(answer) : Effect.void
          },
      },
    )
    // Handlers made on the fly need nothing, as their type can't say.
    const server: Layer.Layer<never> = RpcServer.layer(Api).pipe(
      Layer.provide(Layer.succeed(ClientAuthority, (effect) => effect)),
      Layer.provide(apiLayer(handlers as ApiHandlers)),
      Layer.provide(serverProtocol(emitterPort(channel.port1 as never, (data) => data))),
    ) as Layer.Layer<never>
    await serving(server)
    const client = await connect(channel.port2 as unknown as DomMessagePort)
    return { client, sent, lanes, definition }
  }

  /** What each call was sent, without the command's id, which is the client's own. */
  const without = (payload: unknown) => {
    const { commandId: _id, ...rest } = payload as { commandId?: string }
    return rest
  }

  it('preserves explicit query filters and leaves omitted ones to the runtime', async () => {
    const { client, sent } = await recording({
      ListCanvases: [],
      ListArtifactsDrawing: [],
      ListPresets: [],
      GetTaskFindings: { findings: [], review: null },
      ReadCode: { path: 'src/retry.ts', text: 'const tries = 3', from: 1, total: 1, cut: false },
      GetFileDiff: {
        file: { path: 'src/retry.ts', from: null, status: 'modified', add: 1, del: 0, binary: false, uncommitted: false },
        lines: [],
        truncated: false,
      },
      GetPlanUsage: { accounts: [] },
      GetModelRooms: [],
      GetRunnableRefs: [],
    })
    expect(await client.listCanvases({ projectId: 'p1' })).toEqual([])
    await client.listCanvases({ projectId: 'p1', archived: true })
    expect(await client.listArtifactsDrawing({ projectId: 'p1' })).toEqual([])
    await client.listPresets()
    await client.listPresets({ projectId: 'p1' })
    await client.getTaskFindings({ taskId: 't1' })
    await client.getTaskFindings({ taskId: 't1', review: 'review1' })
    expect((await client.readCode({ threadId: 'th1', path: 'src/retry.ts' })).text).toBe('const tries = 3')
    await client.readCode({ threadId: 'th1', path: 'src/retry.ts', commit: 'abc123', line: 7 })
    await client.readCode({ threadId: 'th1', path: 'docs/flow.png', image: true })
    await client.getFileDiff({ taskId: 't1', path: 'src/retry.ts' })
    await client.getFileDiff({ taskId: 't1', path: 'src/retry.ts', untouched: true })
    await client.getPlanUsage()
    await client.getPlanUsage({ refresh: true })
    await client.getModelRooms()
    await client.getModelRooms({ projectId: 'p1' })
    await client.getRunnableRefs({ projectId: 'p1' })
    await client.getRunnableRefs({ projectId: 'p1', text: 'retry' })
    expect(sent.map(([tag, payload]) => [tag, without(payload)])).toEqual([
      ['ListCanvases', { projectId: 'p1' }],
      ['ListCanvases', { projectId: 'p1', archived: true }],
      ['ListArtifactsDrawing', { projectId: 'p1' }],
      ['ListPresets', {}],
      ['ListPresets', { projectId: 'p1' }],
      ['GetTaskFindings', { taskId: 't1' }],
      ['GetTaskFindings', { taskId: 't1', review: 'review1' }],
      ['ReadCode', { threadId: 'th1', path: 'src/retry.ts' }],
      ['ReadCode', { threadId: 'th1', path: 'src/retry.ts', commit: 'abc123', line: 7 }],
      ['ReadCode', { threadId: 'th1', path: 'docs/flow.png', image: true }],
      ['GetFileDiff', { taskId: 't1', path: 'src/retry.ts' }],
      ['GetFileDiff', { taskId: 't1', path: 'src/retry.ts', untouched: true }],
      ['GetPlanUsage', {}],
      ['GetPlanUsage', { refresh: true }],
      ['GetModelRooms', {}],
      ['GetModelRooms', { projectId: 'p1' }],
      ['GetRunnableRefs', { projectId: 'p1' }],
      ['GetRunnableRefs', { projectId: 'p1', text: 'retry' }],
    ])
    await client.close()
  })

  it('targets Ship, findings, tool roles and joined changes, with a distinct receipt id for each action', async () => {
    const { client, sent } = await recording({ RunIt: { kind: 'asks' } })
    await client.ship({ taskId: 't1' })
    await client.ship({ taskId: 't1', change: 'API' })
    await client.fixAfterMerge({ taskId: 't1' })
    await client.fixAfterMerge({ taskId: 't1', url: 'https://github.com/kestrel/api/pull/12' })
    await client.leaveAfterMerge({ taskId: 't1' })
    await client.leaveAfterMerge({ taskId: 't1', url: 'https://github.com/kestrel/api/pull/12' })
    await client.joinChanges({ taskId: 't1', change: 'API' })
    await client.joinChanges({ taskId: 't1', change: 'API', into: 'Web' })
    await client.setToolRoles({ kind: 'skill', name: 'release-notes', roles: ['lead'], projectId: null })
    await client.setToolRoles({ kind: 'skill', name: 'release-notes', roles: ['reviewer'], projectId: 'p1', repository: 'api' })
    expect(await client.runIt({ taskId: 't1' })).toEqual({ kind: 'asks' })
    await client.runIt({ taskId: 't1', how: 'safe' })
    await client.merge({ taskId: 't1', head: 'abc123', how: 'review' })
    expect(sent.map(([tag, payload]) => [tag, without(payload)])).toEqual([
      ['Ship', { taskId: 't1' }],
      ['Ship', { taskId: 't1', change: 'API' }],
      ['FixAfterMerge', { taskId: 't1' }],
      ['FixAfterMerge', { taskId: 't1', url: 'https://github.com/kestrel/api/pull/12' }],
      ['LeaveAfterMerge', { taskId: 't1' }],
      ['LeaveAfterMerge', { taskId: 't1', url: 'https://github.com/kestrel/api/pull/12' }],
      ['JoinChanges', { taskId: 't1', change: 'API' }],
      ['JoinChanges', { taskId: 't1', change: 'API', into: 'Web' }],
      ['SetToolRoles', { kind: 'skill', name: 'release-notes', roles: ['lead'], projectId: null }],
      ['SetToolRoles', { kind: 'skill', name: 'release-notes', roles: ['reviewer'], projectId: 'p1', repository: 'api' }],
      ['RunIt', { taskId: 't1' }],
      ['RunIt', { taskId: 't1', how: 'safe' }],
      ['Merge', { taskId: 't1', head: 'abc123', how: 'review' }],
    ])
    const ids = sent.map(([, payload]) => (payload as { commandId: string }).commandId)
    expect(ids.every((id) => /^cmd_[0-9a-f]{32}$/.test(id))).toBe(true)
    expect(new Set(ids).size).toBe(ids.length)
    await client.close()
  })

  it('says a read nobody waits on goes behind, while what it starts runs; and nothing else', async () => {
    const { client, lanes } = await recording({
      ListProjects: { cursor: 1, projects: [] },
      GetThreadItems: [],
    })
    await client.listProjects()
    // `getThreadItems` written by hand and `listProjects` made from the contract, alike.
    const reading = client.behind(() => Promise.all([client.getThreadItems('th1', ['i1']), client.listProjects()]))
    // Started after it returns, a read is the person's again.
    await client.getThreadItems('th1', ['i1'])
    await reading
    expect(lanes.toSorted(([a], [b]) => a.localeCompare(b))).toEqual([
      ['GetThreadItems', BACKGROUND],
      ['GetThreadItems', undefined],
      ['ListProjects', undefined],
      ['ListProjects', BACKGROUND],
    ])
    expect(client.behind(() => 'what it returns')).toBe('what it returns')
    // A start that throws leaves nothing behind it.
    expect(() =>
      client.behind(() => {
        throw new Error('no')
      }),
    ).toThrow('no')
    await client.getThreadItems('th1', ['i1'])
    expect(lanes.at(-1)).toEqual(['GetThreadItems', undefined])
    await client.close()
  })

  it('reads several items of a thread in as few calls as they take, each id once, null for one not shown', async () => {
    const said = (id: string) => items.says(id, 'codex', id)
    const { client, sent } = await recording({
      // Every one it was asked for but the odd ones.
      GetThreadItems: (payload: { readonly itemIds: ReadonlyArray<string> }) =>
        Effect.succeed(payload.itemIds.filter((id) => Number(id.slice(1)) % 2 === 0).map(said)),
    })
    const ids = Array.from({ length: THREAD_ITEMS_AT_ONCE + 3 }, (_, at) => `i${at}`)
    const read = await client.getThreadItems('th1', [...ids, 'i0'])
    expect(sent.map(([tag, payload]) => [tag, (payload as { itemIds: ReadonlyArray<string> }).itemIds.length])).toEqual([
      ['GetThreadItems', THREAD_ITEMS_AT_ONCE],
      ['GetThreadItems', 3],
    ])
    expect(read.size).toBe(ids.length)
    expect(read.get('i2')).toMatchObject({ id: 'i2' })
    expect(read.get('i3')).toBeNull()
    expect(await client.getThreadItems('th1', [])).toEqual(new Map())
    expect(sent).toHaveLength(2)
    await client.close()
  })

  it('asks for what streams as it is added, and hears each message whole again', async () => {
    const streamed = (text: string, offset: number) => ({
      _tag: 'Streaming' as const,
      threadId: 'th1',
      itemId: 'i1',
      sequence: 3,
      kind: 'agent_message' as const,
      agentId: 'codex',
      text,
      offset,
    })
    const home = `home_${'1'.repeat(32)}`
    const at = { homeId: home, logs: [{ log: home, sequence: 0, checkpoint: null }] }
    const changed = {
      _tag: 'Changed' as const,
      cursor: 9,
      log: home,
      sequence: 1,
      checkpoint: '2'.repeat(32),
      aggregateType: 'task',
      aggregateId: 't1',
      projectId: null,
      threadId: 'th1',
    }
    const { client, sent } = await recording({
      // Watched from now: from where each log stands as it begins.
      GetConnectionInfo: {
        identity: { homeId: home, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'window' },
        hostDeviceId: `dev_${'3'.repeat(32)}`,
        apiVersion: API_VERSION,
        appVersion: 'fixture',
        positions: at,
      },
      WatchFrom: () =>
        Stream.make(
          streamed('Look', 0),
          streamed('ing at', 4),
          // What came before it never came on this watch: nothing to add it to, so it is left out.
          { ...streamed('lost', 99), itemId: 'i2' },
          streamed(' it.', 10),
          // Sent whole again, as after the runtime forgot it.
          streamed('Looking at it. Done.', 0),
          changed,
        ),
    })
    const heard: Array<WatchEvent> = []
    const unwatch = client.watch((event) => heard.push(event))
    await waitFor(
      async () => heard,
      (events) => events.some((event) => event._tag === 'Changed'),
    )
    unwatch()
    expect(sent.slice(0, 2)).toEqual([
      ['GetConnectionInfo', {}],
      ['WatchFrom', { positions: at, deltas: true }],
    ])
    expect(heard.slice(0, 5)).toEqual(
      [
        { ...streamed('Look', 0), offset: undefined },
        { ...streamed('Looking at', 0), offset: undefined },
        { ...streamed('Looking at it.', 0), offset: undefined },
        { ...streamed('Looking at it. Done.', 0), offset: undefined },
        changed,
      ].map((event) => Object.fromEntries(Object.entries(event).filter(([, value]) => value !== undefined))),
    )
    await client.close()
  })

  it('reads a project’s automations and one of them, and sends each change by its id, with the card’s item where one asks', async () => {
    const { client, sent, definition } = await recording()
    expect((await client.getAutomations({ projectId: 'p1' })).automations.map((one) => one.name)).toEqual(['Morning review'])
    expect((await client.getAutomation({ automationId: 'auto1' })).automation.definition.zone).toBe('Europe/London')
    expect(await client.makeAutomation({ projectId: 'p1', definition })).toBe('auto2')
    expect(await client.makeAutomation({ projectId: 'p1', definition, on: true })).toBe('auto2')
    await client.changeAutomation({ automationId: 'auto1', definition: { ...definition, minutes: 30 } })
    await client.turnOnAutomation({ automationId: 'auto1' })
    await client.turnOnAutomation({ automationId: 'auto1', itemId: 'item1' })
    await client.pauseAutomation({ automationId: 'auto1' })
    await client.runAutomationNow({ automationId: 'auto1' })
    await client.runAutomationNow({ automationId: 'auto1', itemId: 'item2' })
    await client.deleteAutomation({ automationId: 'auto1' })
    await client.undoAutomationChange({ itemId: 'item3' })
    await client.setAutomationPostsReviews({ automationId: 'auto1', on: true })
    await client.setAutomationsPaused({ paused: true })
    expect(sent.map(([tag, payload]) => [tag, without(payload)])).toEqual([
      ['GetAutomations', { projectId: 'p1' }],
      ['GetAutomation', { automationId: 'auto1' }],
      ['MakeAutomation', { projectId: 'p1', definition }],
      ['MakeAutomation', { projectId: 'p1', definition, on: true }],
      ['ChangeAutomation', { automationId: 'auto1', definition: { ...definition, minutes: 30 } }],
      ['TurnOnAutomation', { automationId: 'auto1' }],
      ['TurnOnAutomation', { automationId: 'auto1', itemId: 'item1' }],
      ['PauseAutomation', { automationId: 'auto1' }],
      ['RunAutomationNow', { automationId: 'auto1' }],
      ['RunAutomationNow', { automationId: 'auto1', itemId: 'item2' }],
      ['DeleteAutomation', { automationId: 'auto1' }],
      ['UndoAutomationChange', { itemId: 'item3' }],
      ['SetAutomationPostsReviews', { automationId: 'auto1', on: true }],
      ['SetAutomationsPaused', { paused: true }],
    ])
    // Each command goes under an id of the window's own.
    expect(
      sent
        .filter(([tag]) => !tag.startsWith('Get'))
        .every(([, payload]) => (payload as { commandId: string }).commandId.startsWith('cmd_')),
    ).toBe(true)
    await client.close()
  })
})

describe('messages', () => {
  it('says what went wrong: the runtime’s words, or that it didn’t answer', () => {
    expect(messageOf(new ApiError({ reason: 'NotARepository', message: 'Not a repository' }))).toBe('Not a repository')
    expect(messageOf(new Error('RpcClientError: the port closed'))).toBe(
      "Althar's runtime didn't answer. If it keeps happening, restart Althar.",
    )
  })

  it('says a code in the window’s own words, whatever its home said, and one it has none for as the home said it', () => {
    // A home of another release said it its own way: the window says what this release says of the code.
    const merged = new ApiError({ reason: 'TaskRefused', message: 'Task merged', code: { _tag: 'TaskRefused', why: 'merged' } })
    expect(messageOf(merged)).toBe('The task is merged.')
    // A code a newer home added, or a fact of one this window doesn't know: the home's words.
    expect(messageOf(new ApiError({ reason: 'PollClosed', message: 'That poll is closed.', code: { _tag: 'Unknown' } }))).toBe(
      'That poll is closed.',
    )
    expect(
      messageOf(new ApiError({ reason: 'TaskRefused', message: 'It’s archived.', code: { _tag: 'TaskRefused', why: 'unknown' } })),
    ).toBe('It’s archived.')
    // Never nothing.
    expect(messageOf(new ApiError({ reason: 'Other', message: '' }))).toBe('Althar couldn’t do that.')
    // Refused here before it went: its code, and the words it had before codes.
    expect(refusedHere('ListEditors')).toMatchObject({
      reason: 'HomeKeeps',
      detail: 'ListEditors',
      message: 'This home doesn’t take that from a window on another computer yet.',
      code: { _tag: 'HomeKeeps', call: 'ListEditors' },
    })
    // One only the person's own clients make, which no home takes from a window on another computer: where it's made.
    expect(refusedHere('GetPhoneAccess')).toMatchObject({
      reason: 'Forbidden',
      detail: 'GetPhoneAccess',
      message: 'Pair and remove devices from a window over SSH, or on the home itself.',
      code: { _tag: 'Forbidden', why: 'admin' },
    })
  })

  it('makes command ids as the contract has them', () => {
    expect(newCommandId()).toMatch(/^cmd_[0-9a-f]{32}$/)
    expect(newCommandId()).not.toBe(newCommandId())
  })

  it('takes the port the preload hands on, and nothing else', async () => {
    const target = new EventTarget()
    const received = receivePort(target)
    const { port1 } = new MessageChannel()
    target.dispatchEvent(new MessageEvent('message', { data: 'something else', ports: [port1] }))
    target.dispatchEvent(new MessageEvent('message', { data: 'althar:port' }))
    target.dispatchEvent(new MessageEvent('message', { data: 'althar:port', ports: [port1] }))
    expect(await received).toBe(port1)
    port1.close()
  })
})
