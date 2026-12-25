// @vitest-environment node
import {
  API_VERSION,
  apiLayer,
  ClientAuthority,
  Api,
  ApiError,
  type ConnectionInfo,
  type DomMessagePort,
  emitterPort,
  type PlanStep,
  serverProtocol,
  type HeardEvent,
} from '@althar/contracts'
import { Effect, Exit, Fiber, Layer, Scope, Stream } from 'effect'
import { RpcServer } from 'effect/rpc'
import { afterEach, describe, expect, it } from 'vitest'
import { waitFor } from '@althar/testing'

import { type Client, connect, newProjectId } from '../../../src/renderer/data/client'
import { homeSince, makeQueryClient, reads } from '../../../src/renderer/data/reads'

/*
 * What the window's client puts on the wire for each call: what it was
 * given, and nothing for what it wasn't, so the runtime's own default holds.
 * A stand-in runtime hears each call and refuses it, which a command takes
 * as its answer, so each is heard once.
 */

const scopes: Array<Scope.Closeable> = []
const clients: Array<Client> = []
afterEach(async () => {
  for (const client of clients.splice(0)) await client.close()
  for (const scope of scopes.splice(0)) await Effect.runPromise(Scope.close(scope, Exit.void))
})

interface Heard {
  readonly tag: string
  readonly payload: Record<string, unknown>
}

const workspace = `home_${'1'.repeat(32)}`
/** Where the workspace's own log stands, as the stand-in says it. */
const place = { log: workspace, sequence: 4, checkpoint: '4'.repeat(32) }
const connection: ConnectionInfo = {
  identity: { workspaceId: workspace, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'window' },
  hostDeviceId: `dev_${'3'.repeat(32)}`,
  apiVersion: API_VERSION,
  appVersion: 'fixture',
  positions: { workspaceId: workspace, logs: [place] },
}

/**
 * A runtime that hears every call and refuses it, but saying where its logs stand; asked to watch, it says one change and
 * ends.
 */
const standIn = async (): Promise<{ client: Client; heard: Array<Heard> }> => {
  const channel = new MessageChannel()
  const heard: Array<Heard> = []
  const handlers = new Proxy(
    {},
    {
      get: (_, tag: string) => (payload: Record<string, unknown>) => {
        heard.push({ tag, payload })
        if (tag === 'GetConnectionInfo') return Effect.succeed(connection)
        if (tag === 'WatchFrom')
          return Stream.make({
            _tag: 'Changed' as const,
            cursor: 7,
            log: workspace,
            sequence: 5,
            checkpoint: '5'.repeat(32),
            aggregateType: 'task',
            aggregateId: 't1',
            projectId: 'p1',
            threadId: 'th1',
          })
        return Effect.fail(new ApiError({ reason: 'Heard', message: `Heard ${tag}.` }))
      },
    },
  )
  const scope = await Effect.runPromise(Scope.make())
  scopes.push(scope)
  // Every handler the stand-in has needs nothing, whatever the contract allows them.
  const server = RpcServer.layer(Api).pipe(
    Layer.provide(Layer.succeed(ClientAuthority, (effect) => effect)),
    Layer.provide(apiLayer(Effect.succeed(Api.of(handlers as never)))),
    Layer.provide(serverProtocol(emitterPort(channel.port1 as never, (data) => data))),
  ) as Layer.Layer<never>
  await Effect.runPromise(Effect.forkIn(Layer.launch(server), scope))
  const client = await connect(channel.port2 as unknown as DomMessagePort)
  clients.push(client)
  return { client, heard }
}

/** What the runtime heard of one call, without the command's id. */
const sent = async (heard: Array<Heard>, call: Promise<unknown>) => {
  const failure = await call.then(
    () => null,
    (error: unknown) => error,
  )
  expect(failure).toBeInstanceOf(ApiError)
  const last = heard.at(-1)
  const payload = Object.fromEntries(Object.entries(last?.payload ?? {}).filter(([name]) => name !== 'commandId'))
  return { tag: last?.tag, payload }
}

describe('what the client sends', () => {
  it('opens a project by the id and ink the window drew its mark from, and leaves them to the runtime otherwise', async () => {
    const { client, heard } = await standIn()
    const projectId = newProjectId()
    expect(await sent(heard, client.openProject({ grant: 'grant_1', projectId, ink: 'teal' }))).toEqual({
      tag: 'OpenProject',
      payload: { grant: 'grant_1', projectId, ink: 'teal' },
    })
    expect((await sent(heard, client.openProject({ grant: 'grant_1' }))).payload).toEqual({ grant: 'grant_1' })
  })

  it('reads the collections its store asks together, and saved cards for workspace, with a date where given', async () => {
    const { client, heard } = await standIn()
    const read = reads(client)
    const asks = [
      { key: { of: 'open', projectId: 'p1' } },
      { key: { of: 'settled', projectId: 'p1' }, before: ['2026-10-01T00:00:00.000Z', 't1'] },
    ] as const
    expect(await sent(heard, Effect.runPromise(client.workspace.getCollections(asks)))).toEqual({
      tag: 'GetCollections',
      payload: { collections: asks },
    })
    expect((await sent(heard, makeQueryClient().fetchQuery(read.home()))).payload).toEqual({ cached: true })
    homeSince(client).since = '2026-10-06T18:00:00.000Z'
    expect(await sent(heard, makeQueryClient().fetchQuery(read.home()))).toEqual({
      tag: 'GetHome',
      payload: { since: '2026-10-06T18:00:00.000Z', cached: true },
    })
  })

  it('sends a bounded search or the requested page of the older catalog', async () => {
    const { client, heard } = await standIn()
    const search = { text: 'retry', projectId: 'p1', kinds: ['said'] as const }
    expect(await sent(heard, client.getSearchDocuments(undefined, search))).toEqual({ tag: 'GetSearchDocuments', payload: { search } })
    expect(await sent(heard, client.getSearchDocuments('next'))).toEqual({ tag: 'GetSearchDocuments', payload: { after: 'next' } })
  })

  it('changes a plan’s steps, and how it ends where that was changed too', async () => {
    const { client, heard } = await standIn()
    const steps: ReadonlyArray<PlanStep> = [{ key: 'implement', agentId: 'codex', model: null, skipped: false }]
    expect((await sent(heard, client.changePlan({ planId: 'plan_1', steps }))).payload).toEqual({ planId: 'plan_1', steps })
    expect((await sent(heard, client.changePlan({ planId: 'plan_1', steps, end: 'ready' }))).payload).toEqual({
      planId: 'plan_1',
      steps,
      end: 'ready',
    })
  })

  it('changes the team of a task that has begun', async () => {
    const { client, heard } = await standIn()
    const steps: ReadonlyArray<PlanStep> = [{ key: 'implement', agentId: 'codex', model: null, skipped: false }]
    expect((await sent(heard, client.changeTeam({ taskId: 'task_1', steps }))).payload).toEqual({ taskId: 'task_1', steps })
    expect((await sent(heard, client.declineReview({ taskId: 'task_1' }))).payload).toEqual({ taskId: 'task_1' })
  })

  it('says whether one small change is reviewed after it merges, or goes back to the project’s rule', async () => {
    const { client, heard } = await standIn()
    expect((await sent(heard, client.setReviewAfterMerge({ taskId: 'task_1', review: 'none' }))).payload).toEqual({
      taskId: 'task_1',
      review: 'none',
    })
    expect((await sent(heard, client.setReviewAfterMerge({ taskId: 'task_1', review: null }))).payload).toEqual({
      taskId: 'task_1',
      review: null,
    })
  })

  it('removes an account, anyway only where the person said so', async () => {
    const { client, heard } = await standIn()
    expect((await sent(heard, client.removeAccount({ accountId: 'acc_1' }))).payload).toEqual({ accountId: 'acc_1' })
    expect((await sent(heard, client.removeAccount({ accountId: 'acc_1', anyway: true }))).payload).toEqual({
      accountId: 'acc_1',
      anyway: true,
    })
  })

  it('acts on the task’s own pull request, or on the one it names', async () => {
    const { client, heard } = await standIn()
    const url = 'https://github.com/kestrel/web/pull/4'
    expect((await sent(heard, client.markReady({ taskId: 't1' }))).payload).toEqual({ taskId: 't1' })
    expect((await sent(heard, client.merge({ taskId: 't1', head: 'abc' }))).payload).toEqual({ taskId: 't1', head: 'abc' })
    expect(
      (await sent(heard, client.merge({ taskId: 't1', head: 'abc', url: 'https://github.com/kestrel/api/pull/12', bypassQueue: true })))
        .payload,
    ).toEqual({
      taskId: 't1',
      head: 'abc',
      url: 'https://github.com/kestrel/api/pull/12',
      bypassQueue: true,
    })
    expect((await sent(heard, client.push({ taskId: 't1', head: 'abc' }))).payload).toEqual({ taskId: 't1', head: 'abc' })
    expect((await sent(heard, client.push({ taskId: 't1', head: 'abc', url }))).payload).toEqual({ taskId: 't1', head: 'abc', url })
    expect(await sent(heard, client.replacePullRequest({ taskId: 't1', head: 'abc', replaces: 'def' }))).toEqual({
      tag: 'ReplacePullRequest',
      payload: { taskId: 't1', head: 'abc', replaces: 'def' },
    })
    expect((await sent(heard, client.replacePullRequest({ taskId: 't1', head: 'abc', replaces: 'def', url }))).payload).toEqual({
      taskId: 't1',
      head: 'abc',
      replaces: 'def',
      url,
    })
    expect(await sent(heard, client.mergeNote('t1'))).toEqual({ tag: 'MergeNote', payload: { taskId: 't1' } })
    expect((await sent(heard, client.mergeNote('t1', url))).payload).toEqual({ taskId: 't1', url })
  })

  it('runs the project’s usual runnable, or the one picked', async () => {
    const { client, heard } = await standIn()
    expect(await sent(heard, client.runProject({ projectId: 'p1', taskId: 't1', threadId: 'th1' }))).toEqual({
      tag: 'RunProject',
      payload: { projectId: 'p1', taskId: 't1', threadId: 'th1' },
    })
    expect(
      (await sent(heard, client.runProject({ projectId: 'p1', taskId: null, threadId: null, runnableId: 'rnbl_storybook' }))).payload,
    ).toEqual({
      projectId: 'p1',
      taskId: null,
      threadId: null,
      runnableId: 'rnbl_storybook',
    })
  })

  it('keeps chosen clone destinations and repository grants distinct from runtime defaults', async () => {
    const { client, heard } = await standIn()
    expect(await sent(heard, client.prepareFolder({ grant: 'grant_1' }))).toEqual({
      tag: 'PrepareFolder',
      payload: { grant: 'grant_1' },
    })
    expect((await sent(heard, client.prepareFolder({ grant: 'grant_1', path: '/code/api' }))).payload).toEqual({
      grant: 'grant_1',
      path: '/code/api',
    })
    const from = { url: 'https://github.com/kestrel/api.git' }
    expect(await sent(heard, client.cloneRepository({ grant: 'grant_1', from }))).toEqual({
      tag: 'CloneRepository',
      payload: { grant: 'grant_1', from },
    })
    expect((await sent(heard, client.cloneRepository({ grant: 'grant_1', from, folder: 'backend' }))).payload).toEqual({
      grant: 'grant_1',
      from,
      folder: 'backend',
    })
    const repositories = [{ grant: 'grant_2', path: '/code/api' }]
    expect((await sent(heard, client.openProject({ grant: 'grant_1', name: 'Kestrel', repositories }))).payload).toEqual({
      grant: 'grant_1',
      name: 'Kestrel',
      repositories,
    })
  })

  it('reads working changes by default and named revisions or untouched files on request', async () => {
    const { client, heard } = await standIn()
    const path = 'src/index.ts'
    expect(await sent(heard, client.getFileDiff({ taskId: 't1', path }))).toEqual({
      tag: 'GetFileDiff',
      payload: { taskId: 't1', path },
    })
    expect((await sent(heard, client.getFileDiff({ taskId: 't1', path, untouched: true }))).payload).toEqual({
      taskId: 't1',
      path,
      untouched: true,
    })
    expect(await sent(heard, client.readCode({ threadId: 'th1', path }))).toEqual({ tag: 'ReadCode', payload: { threadId: 'th1', path } })
    expect((await sent(heard, client.readCode({ threadId: 'th1', path, commit: 'abc', line: 42 }))).payload).toEqual({
      threadId: 'th1',
      path,
      commit: 'abc',
      line: 42,
    })
    expect((await sent(heard, client.readCode({ threadId: 'th1', path: 'icon.png', image: true }))).payload).toEqual({
      threadId: 'th1',
      path: 'icon.png',
      image: true,
    })
    expect(await sent(heard, client.getTaskFindings({ taskId: 't1' }))).toEqual({ tag: 'GetTaskFindings', payload: { taskId: 't1' } })
    expect((await sent(heard, client.getTaskFindings({ taskId: 't1', review: 'review_2' }))).payload).toEqual({
      taskId: 't1',
      review: 'review_2',
    })
  })

  it('lists archived artifacts only on request and sets a project default only when saving asks for it', async () => {
    const { client, heard } = await standIn()
    expect(await sent(heard, client.listCanvases({ projectId: 'p1', archived: true }))).toEqual({
      tag: 'ListCanvases',
      payload: { projectId: 'p1', archived: true },
    })
    expect((await sent(heard, client.listCanvases({ projectId: 'p1' }))).payload).toEqual({ projectId: 'p1' })
    const save = { canvasId: 'cv1', repositoryId: 'repo_1', path: 'docs/design.md', how: 'pr', follow: false } as const
    expect(await sent(heard, client.saveCanvas(save))).toEqual({ tag: 'SaveCanvas', payload: save })
    expect((await sent(heard, client.saveCanvas({ ...save, follow: true, makeHome: true }))).payload).toEqual({
      ...save,
      follow: true,
      makeHome: true,
    })
    expect(await sent(heard, client.stopSavingCanvas({ canvasId: 'cv1' }))).toEqual({
      tag: 'StopSavingCanvas',
      payload: { canvasId: 'cv1' },
    })
  })

  it('keeps terminal keystrokes out of the command retry path', async () => {
    const { client, heard } = await standIn()
    expect(await sent(heard, client.writeTerminal({ id: 'term_1', data: 'ls\n' }))).toEqual({
      tag: 'WriteTerminal',
      payload: { id: 'term_1', data: 'ls\n' },
    })
    expect(await sent(heard, client.resizeTerminal({ id: 'term_1', cols: 120, rows: 35 }))).toEqual({
      tag: 'ResizeTerminal',
      payload: { id: 'term_1', cols: 120, rows: 35 },
    })
    expect(await sent(heard, client.closeTerminal({ id: 'term_1' }))).toEqual({ tag: 'CloseTerminal', payload: { id: 'term_1' } })
    expect(heard.map(({ tag }) => tag)).toEqual(['WriteTerminal', 'ResizeTerminal', 'CloseTerminal'])
    expect(heard[0]?.payload).not.toHaveProperty('commandId')
    expect(heard[2]?.payload.commandId).toMatch(/^cmd_/)
  })

  it('watches the logs from where its store stands, with the objects it wants, and what happens now apart, its words as they grow', async () => {
    const { client, heard } = await standIn()
    const events: Array<HeardEvent> = []
    const positions = { workspaceId: workspace, logs: [place] }
    const watch = Effect.runFork(
      Stream.runForEach(client.workspace.watchFrom(positions, { kinds: ['card'] }), (event) => Effect.sync(() => events.push(event))),
    )
    await waitFor(() => events.length)
    Effect.runFork(Fiber.interrupt(watch))
    expect(heard.find((one) => one.tag === 'WatchFrom')?.payload).toEqual({ positions, objects: { kinds: ['card'] }, live: false })
    expect(events[0]).toMatchObject({ _tag: 'Changed', cursor: 7, sequence: 5 })
    const unwatch = client.watchLive(() => undefined)
    await waitFor(() => heard.find((one) => one.tag === 'WatchLive'))
    unwatch()
    expect(heard.find((one) => one.tag === 'WatchLive')?.payload).toEqual({ deltas: true })
  })
})
