import { EventEmitter } from 'node:events'
import { create, fromBinary, toBinary, type MessageInitShape } from '@bufbuild/protobuf'
import { expect, it, vi } from 'vitest'

import { KEPT_RUN_GONE, makeAgentWorkerPool, type AgentRunLedger, type AgentRunAssignment } from '../../src/agentRuns/agentRuns.ts'
import { AgentHomeFrameSchema, AgentRunOutcome, AgentWorkerFrameSchema, type AgentHomeFrame } from '../../src/index.ts'

/*
 * A task's folder on a worker, with its lead at work in it as a helper, while the workspace's connection to the worker drops
 * mid-turn: the worker keeps both going, and the workspace keeps what it gave the runtime of them. Once the worker's next stream
 * says it kept the run, the workspace takes it up again there, naming what it has of what the lead said, and sends again what
 * the worker didn't take of what the lead was sent: the lead's conversation carries on whole, as if nothing dropped. A
 * worker that comes back without the run loses it, and the lead with it, in words that say so.
 */

const workerId = `wrk_${'1'.repeat(32)}`
const projectId = `proj_${'3'.repeat(32)}`
const folderId = `ws_${'4'.repeat(32)}`
const lead = `proc_${'7'.repeat(32)}`

/** The worker's side of a gRPC stream, as the workspace's side of it sees it. */
class Call extends EventEmitter {
  readonly written: Buffer[] = []
  readonly cancelled = false
  readonly writableLength = 0
  ended = false
  constructor() {
    super()
    this.on('error', () => undefined)
  }
  write(bytes: Buffer, done?: () => void) {
    this.written.push(bytes)
    done?.()
    return true
  }
  end() {
    this.ended = true
  }
  pause() {
    return this
  }
  resume() {
    return this
  }
  isPaused() {
    return false
  }
}

const send = (call: Call, payload: MessageInitShape<typeof AgentWorkerFrameSchema>['payload']) =>
  call.emit(
    'data',
    Buffer.from(
      toBinary(AgentWorkerFrameSchema, create(AgentWorkerFrameSchema, { payload } as MessageInitShape<typeof AgentWorkerFrameSchema>)),
    ),
  )
const frames = (call: Call): ReadonlyArray<AgentHomeFrame['payload']> =>
  call.written.map((bytes) => fromBinary(AgentHomeFrameSchema, bytes).payload)
const last = <C extends NonNullable<AgentHomeFrame['payload']['case']>>(call: Call, kind: C) => {
  const found = frames(call).findLast((frame) => frame.case === kind)
  if (found === undefined) throw new Error(`Expected the workspace to send ${kind}.`)
  return found as Extract<AgentHomeFrame['payload'], { case: C }>
}
/** What the workspace sent the lead on a stream, as text. */
const kindsOf = (call: Call) => frames(call).map((frame) => frame.case)
const sentTo = (call: Call) =>
  frames(call)
    .flatMap((frame) => (frame.case === 'helperInput' ? [Buffer.from(frame.value.data).toString()] : []))
    .join('')

const hello = (call: Call, detachedRuns: ReadonlyArray<string> = [], version = 1) =>
  send(call, {
    case: 'hello',
    value: {
      version,
      workerId,
      journalId: `wjn_${'6'.repeat(32)}`,
      // From version 2 a worker names its connection too.
      ...(version >= 2 ? { connectionId: `wcn_${'6'.repeat(32)}` } : {}),
      sideBySide: true,
      capabilities: [
        { projectId, providerId: 'claude-code', folderRuns: true, keptHelpers: true, managedCommands: true, helperAgents: true },
      ],
      detachedRuns: [...detachedRuns],
    },
  })

/** A workspace with a worker, its task's folder open there and its lead at work in it, as the runtime opens them. */
const openFolder = async (version = 1) => {
  const outstanding: Array<AgentRunAssignment> = []
  const lost: Array<string> = []
  const pool = makeAgentWorkerPool(
    {
      bind: () => true,
      permits: () => true,
      permitsRun: () => true,
      outstanding: () => outstanding,
      begin: (_workerId, run) => {
        outstanding.push(run)
        return true
      },
      finish: (_workerId, exit) => {
        const at = outstanding.findIndex((run) => run.runId === exit.runId)
        if (at >= 0) outstanding.splice(at, 1)
        return true
      },
    } satisfies AgentRunLedger,
    undefined,
    { takesKeptRuns: true },
  )
  pool.keepRuns({ wants: () => undefined, taken: () => undefined, lost: (_workerId, runId) => void lost.push(runId) })
  const first = new Call()
  pool.connect(first as never, `home_${'5'.repeat(32)}`, () => workerId)
  hello(first, [], version)
  expect(last(first, 'hello').value.keepsHelpers).toBe(true)
  const opening = pool.start(workerId, { projectId, providerId: '', folderId }, { keep: true })
  await vi.waitFor(() => expect(frames(first).some((frame) => frame.case === 'start')).toBe(true))
  const start = last(first, 'start')
  expect(start.value.keep).toBe(true)
  const runId = start.value.runId
  send(first, { case: 'ready', value: { runId, workspacePath: '/private/worker/workspace' } })
  const folder = await opening
  const said: Array<string> = []
  const starting = folder.startHelper!({
    id: lead,
    directory: '',
    providerId: 'claude-code',
    output: (bytes) => void said.push(Buffer.from(bytes).toString()),
  })
  await vi.waitFor(() => expect(last(first, 'helperStart').value.managed?.commandId).toBe(lead))
  send(first, { case: 'managedReady', value: { runId, commandId: lead } })
  const agent = await starting
  return { pool, folder, agent, runId, said: () => said.join(''), first, lost, outstanding }
}

it('keeps a lead on a worker going through a dropped connection and takes it up again where its conversation was', async () => {
  const { pool, folder, agent, runId, said, first } = await openFolder()
  let ended = false
  void agent.exit.then(
    () => (ended = true),
    () => (ended = true),
  )
  void folder.exit.then(
    () => (ended = true),
    () => (ended = true),
  )
  // Mid-turn: the lead is sent a prompt, and starts to answer.
  await agent.write!(Buffer.from('prompt one'))
  expect(sentTo(first)).toBe('prompt one')
  send(first, { case: 'managedOutput', value: { managed: { runId, commandId: lead }, data: Buffer.from('thinking…') } })
  expect(said()).toBe('thinking…')

  // The connection drops. Nothing ends: the folder is away, and what the lead is sent meanwhile waits for it.
  first.emit('close')
  expect(folder.away?.()).toBe(true)
  expect(folder.ownsRun()).toBe(false)
  await expect(folder.readPatch('a'.repeat(40), 'b'.repeat(40))).rejects.toThrow('isn’t connected now')
  await agent.write!(Buffer.from(' and two'))
  await Promise.resolve()
  expect(ended).toBe(false)

  // The worker's next stream says it kept the run: the workspace takes it up again, saying what it has of what the lead said.
  const second = new Call()
  pool.connect(second as never, `home_${'5'.repeat(32)}`, () => workerId)
  hello(second, [runId])
  const resume = last(second, 'resume')
  expect(resume.value.runId).toBe(runId)
  expect(resume.value.helpers).toMatchObject([{ commandId: lead, outputReceived: BigInt(Buffer.byteLength('thinking…')) }])
  // The worker took only "prompt" of what the lead was sent before the drop: the rest goes again, then what came after.
  send(second, {
    case: 'resumed',
    value: { runId, workspacePath: '/private/worker/workspace', helpers: [{ commandId: lead, inputReceived: 6n }] },
  })
  await vi.waitFor(() => expect(sentTo(second)).toBe(' one and two'))
  expect(folder.away?.()).toBe(false)
  expect(folder.ownsRun()).toBe(true)
  // What it said meanwhile comes, and the lead carries on in the same conversation.
  send(second, { case: 'managedOutput', value: { managed: { runId, commandId: lead }, data: Buffer.from(' done.') } })
  expect(said()).toBe('thinking… done.')
  await agent.write!(Buffer.from('prompt three'))
  expect(sentTo(second)).toBe(' one and twoprompt three')
  expect(ended).toBe(false)

  // Stopped by the person, it stops on the stream that has it now.
  const stopping = agent.stop()
  expect(last(second, 'managedStop').value.commandId).toBe(lead)
  send(second, { case: 'managedExit', value: { managed: { runId, commandId: lead }, outcome: AgentRunOutcome.STOPPED } })
  await stopping
  await expect(agent.exit).resolves.toMatchObject({ outcome: AgentRunOutcome.STOPPED })
})

it('lets a kept folder’s stream go without stopping it, for its worker to keep through an update, and takes it up again', async () => {
  const { pool, folder, agent, runId, first } = await openFolder()
  const stopping = folder.stop
  let stopped = false
  void agent.exit.then(
    () => (stopped = true),
    () => (stopped = true),
  )
  folder.release?.()
  // Its stream ended by the workspace, as one that drops: nothing told to stop, the folder away until the worker brings it back.
  expect(first.ended).toBe(true)
  expect(kindsOf(first)).not.toContain('stop')
  expect(folder.away?.()).toBe(true)
  await Promise.resolve()
  expect(stopped).toBe(false)
  const second = new Call()
  pool.connect(second as never, `home_${'5'.repeat(32)}`, () => workerId)
  hello(second, [runId])
  expect(last(second, 'resume').value.runId).toBe(runId)
  send(second, {
    case: 'resumed',
    value: { runId, workspacePath: '/private/worker/workspace', helpers: [{ commandId: lead, inputReceived: 0n }] },
  })
  await vi.waitFor(() => expect(folder.ownsRun()).toBe(true))
  expect(folder.stop).toBe(stopping)
})

it('loses a kept lead, in words that say why, where its worker comes back without its run', async () => {
  const { pool, folder, agent, runId, first, lost } = await openFolder()
  first.emit('close')
  const second = new Call()
  pool.connect(second as never, `home_${'5'.repeat(32)}`, () => workerId)
  // Restarted meanwhile: its hello names nothing it kept.
  hello(second)
  await expect(agent.exit).rejects.toThrow(KEPT_RUN_GONE)
  await expect(folder.exit).rejects.toThrow(KEPT_RUN_GONE)
  expect(last(second, 'reconcile').value.runId).toBe(runId)
  expect(lost).toEqual([runId])
})

it('stops a kept lead the worker came back without, and keeps the rest of its run', async () => {
  const { pool, folder, agent, runId, first } = await openFolder()
  first.emit('close')
  const second = new Call()
  pool.connect(second as never, `home_${'5'.repeat(32)}`, () => workerId)
  hello(second, [runId])
  // The worker kept the folder, but not the lead (it lost what the lead said meanwhile).
  send(second, { case: 'resumed', value: { runId, workspacePath: '/private/worker/workspace' } })
  await expect(agent.exit).rejects.toThrow('without this agent')
  expect(folder.away?.()).toBe(false)
})

it('tells a kept lead its worker holds its folder no more, rather than that its folder ended', async () => {
  const { pool, agent, runId, first } = await openFolder(2)
  first.emit('close')
  const second = new Call()
  pool.connect(second as never, `home_${'5'.repeat(32)}`, () => workerId)
  hello(second, [runId], 2)
  // Its worker started again: asked to take the folder up, it can't say how it ended.
  expect(last(second, 'resume').value.runId).toBe(runId)
  send(second, { case: 'exit', value: { runId, outcome: AgentRunOutcome.UNCONFIRMED } })
  await expect(agent.exit).rejects.toThrow(KEPT_RUN_GONE)
})

it('lets a kept lead go where it is stopped while the worker is away, for the worker to stop as it comes back', async () => {
  const { pool, agent, runId, first } = await openFolder()
  first.emit('close')
  await expect(agent.stop()).rejects.toThrow('could not confirm')
  const second = new Call()
  pool.connect(second as never, `home_${'5'.repeat(32)}`, () => workerId)
  hello(second, [runId])
  // Taken up without it: the worker stops it.
  expect(last(second, 'resume').value.helpers).toEqual([])
})

it('keeps a lead going where its worker can’t confirm its folder ended, as one whose lease ran out while the workspace slept says', async () => {
  const { pool, folder, agent, runId, first, outstanding } = await openFolder()
  let ended = false
  for (const exit of [agent.exit, folder.exit])
    void exit.then(
      () => (ended = true),
      () => (ended = true),
    )
  // An older worker kept the folder going as its lease ran out, and said an end it couldn't confirm, which the workspace
  // reads as it wakes: its stream lost, nothing of the run ended.
  send(first, { case: 'exit', value: { runId, outcome: AgentRunOutcome.UNCONFIRMED } })
  await Promise.resolve()
  expect([ended, folder.away?.(), outstanding.map((run) => run.runId)]).toEqual([false, true, [runId]])
  // Its next stream names the run kept: taken up again with its lead, which carries on.
  const second = new Call()
  pool.connect(second as never, `home_${'5'.repeat(32)}`, () => workerId)
  hello(second, [runId])
  expect(last(second, 'resume').value.helpers).toMatchObject([{ commandId: lead }])
  send(second, {
    case: 'resumed',
    value: { runId, workspacePath: '/private/worker/workspace', helpers: [{ commandId: lead, inputReceived: 0n }] },
  })
  await vi.waitFor(() => expect(folder.away?.()).toBe(false))
  expect(ended).toBe(false)
})
