import { createHash } from 'node:crypto'
import { setImmediate as nextTurn } from 'node:timers/promises'
import { status } from '@grpc/grpc-js'
import { describe, expect, it, vi } from 'vitest'

import { isWorkerBusy, readBytes, type WorkerCheckout } from '../../src/agentRuns/agentRuns.ts'
import { AgentRunOutcome, AgentSkillFilesSchema, AgentWorkspaceSetupSchema } from '../../src/index.ts'
import { fromBinary } from '@bufbuild/protobuf'
import { connect, ended, frames, head, home, kinds, last, projectId, said, send, tree, workerId, folderId, type Call } from './worker.ts'

/*
 * An agent run on a worker, as its home's pool starts it: the workspace records it and sends its start, with the task's
 * checkout, setup and skills after it; the worker says it is ready, and from then the run's input and output pass on the
 * stream until the worker says how it ended, which the workspace records before it lets the run go. What the worker says out
 * of turn, or can't have, ends the stream with why, and the run is lost, never left half-started.
 */

const placement = { projectId, providerId: 'codex', folderId }
const workspacePath = '/private/worker/workspaces/task'
const digest = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest()

/** A checkout of `bytes`, as the workspace stages one for a worker. */
const checkoutOf = (bytes: Uint8Array, given: Partial<WorkerCheckout> = {}): WorkerCheckout => ({
  size: bytes.byteLength,
  sha256: digest(bytes),
  head,
  contents: async function* () {
    yield bytes
  },
  ...given,
})

/** A run started on a connected worker, the start the workspace sent, and the stream it went on. */
const starting = async (options: Parameters<ReturnType<typeof home>['pool']['start']>[2] = {}, hello = {}) => {
  const made = home()
  const call = connect(made.pool, hello)
  const process = made.pool.start(workerId, placement, options)
  void process.catch(() => undefined)
  const start = await said(call, 'start')
  return { ...made, call, process, runId: start.value.runId, start }
}

/** A run the worker said is ready. */
const running = async (options: Parameters<ReturnType<typeof home>['pool']['start']>[2] = {}, hello = {}, ready = {}) => {
  const started = await starting(options, hello)
  send(started.call, { case: 'ready', value: { runId: started.runId, workspacePath, ...ready } })
  return { ...started, run: await started.process }
}

const exit = (call: Call, runId: string, outcome: AgentRunOutcome, more = {}) =>
  send(call, { case: 'exit', value: { runId, outcome, ...more } })

describe('a run', () => {
  it('is recorded before its start is sent, and ready where the worker says its folder', async () => {
    const { call, process, runId, start, outstanding, pool } = await starting()
    expect(start.value).toMatchObject({ projectId, providerId: 'codex', workspaceId: folderId, tools: false })
    expect(outstanding).toEqual([{ ...placement, runId }])
    expect(pool.list(projectId)[0]).toMatchObject({ busy: true, running: 1 })
    send(call, { case: 'ready', value: { runId, workspacePath } })
    const run = await process
    expect(run).toMatchObject({ runId, workspacePath, copiesStaging: false })
    expect(run.ownsRun()).toBe(true)
  })

  it('passes the agent’s output on, and what it is given to the worker in frames of 2 KiB', async () => {
    const { call, run, runId } = await running()
    send(call, { case: 'output', value: { runId, data: Buffer.from('hello') } })
    expect(run.output.read()?.toString()).toBe('hello')
    await run.write(new Uint8Array(5_000))
    const input = frames(call).flatMap((frame) => (frame.case === 'input' ? [frame.value.data.byteLength] : []))
    expect(input).toEqual([2_048, 2_048, 904])
  })

  it('ends as the worker says, recorded in the ledger, and its stream with it', async () => {
    const { call, run, runId, finished, outstanding } = await running()
    exit(call, runId, AgentRunOutcome.EXITED, { exitCode: 0 })
    expect(await run.exit).toMatchObject({ runId, outcome: AgentRunOutcome.EXITED, exitCode: 0 })
    expect(finished.map((one) => one.runId)).toEqual([runId])
    expect(outstanding).toEqual([])
    expect(call.ended).toBe(true)
    expect(run.ownsRun()).toBe(false)
    await expect(run.write(new Uint8Array(1))).rejects.toThrow('The worker agent no longer owns this run.')
  })

  it('stops when asked, once the worker confirms it', async () => {
    const { call, run, runId } = await running()
    const stopping = run.stop()
    expect(last(call, 'stop').value.runId).toBe(runId)
    expect(run.stop()).toBe(stopping)
    // What the agent still says as it stops is let go.
    send(call, { case: 'output', value: { runId, data: Buffer.from('late') } })
    exit(call, runId, AgentRunOutcome.STOPPED)
    expect(await stopping).toMatchObject({ outcome: AgentRunOutcome.STOPPED })
  })

  it('is lost with its stream where the worker never confirms it stopped', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      const { call, run } = await running()
      const stopping = run.stop()
      vi.advanceTimersByTime(6_000)
      await expect(stopping).rejects.toThrow('The worker did not confirm that the agent stopped.')
      expect(ended(call)).toEqual([{ code: status.DEADLINE_EXCEEDED, message: 'The worker did not confirm that the agent stopped.' }])
    } finally {
      vi.useRealTimers()
    }
  })

  it('stops where the workspace no longer grants it, though the stream goes on to confirm it', async () => {
    let granted = true
    const made = home()
    const call = connect(made.pool)
    const process = made.pool.start(workerId, placement)
    const { value } = await said(call, 'start')
    send(call, { case: 'ready', value: { runId: value.runId, workspacePath } })
    const run = await process
    const permitsRun = made.ledger.permitsRun
    Object.assign(made.ledger, { permitsRun: (worker: string, runId: string) => granted && permitsRun(worker, runId) })
    granted = false
    send(call, { case: 'output', value: { runId: value.runId, data: Buffer.from('more') } })
    expect(last(call, 'stop').value.runId).toBe(value.runId)
    expect(run.output.read()).toBeNull()
    granted = true
    exit(call, value.runId, AgentRunOutcome.STOPPED)
    expect(await run.exit).toMatchObject({ outcome: AgentRunOutcome.STOPPED })
  })

  it('keeps the worker’s words of a launch that failed once the run was ready', async () => {
    const made = await starting()
    send(made.call, { case: 'ready', value: { runId: made.runId, workspacePath } })
    const run = await made.process
    const problem = 'Could not start the configured agent: permission denied.'
    exit(made.call, made.runId, AgentRunOutcome.START_FAILED, { problem })
    expect(await run.exit).toMatchObject({ outcome: AgentRunOutcome.START_FAILED, problem })
  })

  it('fails to start in the worker’s own words, or as busy where another run holds its account', async () => {
    const plain = await starting()
    exit(plain.call, plain.runId, AgentRunOutcome.START_FAILED, { problem: 'The disk has 2 GB free; the checkout needs 3 GB.' })
    await expect(plain.process).rejects.toThrow('The disk has 2 GB free; the checkout needs 3 GB.')
    const unsaid = await starting()
    exit(unsaid.call, unsaid.runId, AgentRunOutcome.START_FAILED, { problem: 'two\nlines' })
    await expect(unsaid.process).rejects.toThrow('The worker could not start the agent. Check the worker log and provider setup.')
    const busy = await starting()
    exit(busy.call, busy.runId, AgentRunOutcome.START_FAILED, { workerBusy: true })
    const error = await busy.process.catch((caught: unknown) => caught)
    expect(isWorkerBusy(error)).toBe(true)
    expect(isWorkerBusy(new Error('busy'))).toBe(false)
  })

  it('is lost where the worker doesn’t start it in time, or its stream closes first', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      const late = home()
      const call = connect(late.pool)
      const process = late.pool.start(workerId, placement)
      void process.catch(() => undefined)
      await vi.waitFor(() => expect(kinds(call)).toContain('start'))
      // The worker's heartbeats keep its stream; its start has thirty seconds.
      for (let sequence = 1; sequence <= 4; sequence++) {
        vi.advanceTimersByTime(7_000)
        send(call, { case: 'heartbeat', value: { sequence } })
      }
      vi.advanceTimersByTime(2_000)
      await expect(process).rejects.toThrow('The worker did not start the agent in time.')
    } finally {
      vi.useRealTimers()
    }
    const { call, process } = await starting()
    call.emit('close')
    await expect(process).rejects.toThrow('The worker connection closed before it confirmed the agent had stopped.')
  })

  it('is cancelled by its signal before or after its start is sent', async () => {
    const before = home()
    connect(before.pool)
    await expect(before.pool.start(workerId, placement, { signal: AbortSignal.abort() })).rejects.toThrow('The agent start was cancelled.')
    const controller = new AbortController()
    const { call, process, runId } = await starting({ signal: controller.signal })
    controller.abort()
    await expect(process).rejects.toThrow('The agent start was cancelled.')
    expect(last(call, 'stop').value.runId).toBe(runId)
  })

  it('carries what the worker found its agent needs: its tools’ port, skills and local MCP commands', async () => {
    const skills = [{ path: 'notes/SKILL.md', data: Buffer.from('# Notes'), executable: false }]
    const { call, process, runId, start } = await starting(
      { toolPort: 4100, skills },
      { capabilities: [{ projectId, providerId: 'codex', skillFiles: true }] },
    )
    expect(start.value).toMatchObject({ tools: true, skills: { size: expect.any(Number) } })
    const sent = await said(call, 'skillsChunk')
    expect(fromBinary(AgentSkillFilesSchema, sent.value.data).files.map((file) => file.path)).toEqual(['notes/SKILL.md'])
    const folder = workspacePath.slice(0, workspacePath.lastIndexOf('/'))
    send(call, {
      case: 'ready',
      value: {
        runId,
        workspacePath,
        toolsPort: 4200,
        skillsPath: `${folder}/.${runId}.skills`,
        mcpCommands: [{ name: 'browser', executable: '/usr/local/bin/browser-mcp' }],
      },
    })
    expect(await process).toMatchObject({
      toolPort: 4200,
      skillsPath: `${folder}/.${runId}.skills`,
      localMcp: [{ name: 'browser', executable: '/usr/local/bin/browser-mcp' }],
    })
  })

  it('sends its checkout in frames after its start, and its setup with what it ran', async () => {
    const bytes = new Uint8Array(3_000).fill(7)
    const setup = { directory: '', commands: ['bun install'], tools: [{ name: 'bun', version: 'latest' }] }
    const { call, process, runId, start } = await starting(
      { checkout: checkoutOf(bytes, { staged: 'd'.repeat(40) }), setup },
      { capabilities: [{ projectId, providerId: 'codex', workspaceSetup: true }] },
    )
    expect(start.value.source).toMatchObject({ size: 3_000, head, index: 'd'.repeat(40) })
    const plan = await said(call, 'setupChunk')
    expect(fromBinary(AgentWorkspaceSetupSchema, plan.value.data)).toMatchObject({ commands: ['bun install'] })
    await vi.waitFor(() =>
      expect(frames(call).flatMap((frame) => (frame.case === 'checkout' ? [frame.value.data.byteLength] : []))).toEqual([2_048, 952]),
    )
    send(call, { case: 'ready', value: { runId, workspacePath, setup: { exitCode: 0, outputTail: Buffer.from('installed') } } })
    expect((await process).setup).toMatchObject({ exitCode: 0 })
  })

  it('ends its stream where its checkout isn’t the size it said', async () => {
    const bytes = new Uint8Array(10)
    const { call, process } = await starting({ checkout: checkoutOf(bytes, { size: 20 }) })
    await expect(process).rejects.toThrow('Could not send the project folder to the worker.')
    expect(ended(call)).toEqual([{ code: status.UNAVAILABLE, message: 'Could not send the project folder to the worker.' }])
  })

  it('waits to send its checkout where the worker reserves its account first', async () => {
    const bytes = new Uint8Array(10)
    const { call, process, runId } = await starting({ checkout: checkoutOf(bytes) }, { reserveBeforeTransfer: true })
    expect(kinds(call)).not.toContain('checkout')
    send(call, { case: 'accepted', value: { runId } })
    await said(call, 'checkout')
    send(call, { case: 'accepted', value: { runId } })
    expect(ended(call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent an unexpected run reservation.' }])
    await expect(process).rejects.toThrow('The worker sent an unexpected run reservation.')
  })

  it('records what its send carried into the worker’s copy of the history, once it is ready', async () => {
    const { pool, call, runId, process } = await starting(
      { checkout: checkoutOf(new Uint8Array(4), { basis: 'e'.repeat(40) }) },
      { keepsHistory: true },
    )
    expect(pool.history(workerId, projectId)?.commits).toEqual([])
    send(call, { case: 'ready', value: { runId, workspacePath } })
    await process
    expect(pool.history(workerId, projectId)?.commits).toEqual([head, 'e'.repeat(40)])
  })

  it('opens its tools for the run that holds them, four at most, and closes them as it stops', async () => {
    const { pool, run, runId } = await running({ toolPort: 4100 }, {}, { toolsPort: 4200 })
    const invalidated: number[] = []
    const opened = [0, 1, 2, 3, 4].map((at) => pool.openTools(workerId, runId, () => void invalidated.push(at)))
    expect(opened.map((one) => one?.port)).toEqual([4100, 4100, 4100, 4100, undefined])
    expect(pool.openTools(workerId, `war_${'0'.repeat(32)}`, () => undefined)).toBeUndefined()
    expect(opened[0]?.active()).toBe(true)
    opened[0]?.release()
    void run.stop()
    expect(invalidated).toEqual([1, 2, 3])
    expect(opened[1]?.active()).toBe(false)
  })
})

describe('a start', () => {
  it('is refused where the worker can’t take it, saying why', async () => {
    const { pool } = home({ permits: (_worker, project) => project === projectId })
    connect(pool, { capabilities: [{ projectId, providerId: 'codex' }] })
    const refused = (given: Partial<typeof placement>, options: Parameters<typeof pool.start>[2] = {}) =>
      pool.start(workerId, { ...placement, ...given }, options).then(
        () => 'started',
        (error: Error) => error.message,
      )
    expect(await refused({ providerId: 'claude-code' })).toBe('This agent isn’t available on the worker. See Settings › Computers.')
    expect(await refused({ projectId: `proj_${'9'.repeat(32)}` })).toBe(
      'This agent isn’t available on the worker. See Settings › Computers.',
    )
    expect(await refused({ providerId: '' })).toBe('Update this worker to open a task’s folder there with no agent of its own.')
    expect(await refused({ folderId: 'ws_1' })).toBe('The worker needs a valid folder ID.')
    expect(await refused({}, { toolPort: 70_000 })).toBe('The worker needs a valid local tool server port.')
    expect(await refused({}, { keep: true })).toBe('Only a task’s folder is kept through the workspace’s absence.')
    expect(await refused({}, { requireReady: true })).toBe('The worker hasn’t checked it can run a task yet.')
    expect(await refused({}, { checkout: checkoutOf(new Uint8Array(4), { head: 'main' }) })).toBe(
      'The worker needs a valid, bounded Git bundle.',
    )
    expect(await refused({}, { skills: [{ path: 'a/SKILL.md', data: Buffer.from('a'), executable: false }] })).toBe(
      'Update this worker to load the selected skills.',
    )
    expect(await refused({}, { setup: { directory: '', commands: ['make'] } })).toBe(
      'Update this worker to run the project’s setup in its task checkout.',
    )
    const repositories = [
      { folderId, directory: 'app', checkout: checkoutOf(new Uint8Array(4)) },
      { folderId: `ws_${'8'.repeat(32)}`, directory: 'lib', checkout: checkoutOf(new Uint8Array(4)) },
    ]
    expect(await refused({}, { repositories })).toBe('Update this worker to run a task with several repositories.')
    expect(await refused({}, { repositories: repositories.slice(0, 1) })).toBe('The worker needs a valid, bounded set of Git repositories.')
    expect(
      await refused({}, { repositories: repositories.map((one) => ({ ...one, checkout: { ...one.checkout, size: 200 * 1024 * 1024 } })) }),
    ).toMatch(/^The task’s repositories come to 400 MB together; this worker takes at most 256 MB at once on its release\./)
    expect(
      await home()
        .pool.start(workerId, placement)
        .catch((error: Error) => error.message),
    ).toBe('This agent isn’t available on the worker. See Settings › Computers.')
  })

  it('is refused while another run holds an older worker’s one stream', async () => {
    const { pool, process } = await starting()
    void process
    await expect(pool.start(workerId, { ...placement, folderId: `ws_${'8'.repeat(32)}` })).rejects.toSatisfy(isWorkerBusy)
  })

  it('waits for the next stream of a worker that runs tasks side by side, ten seconds at most, or until it is cancelled', async () => {
    const { pool, call } = await starting({}, { sideBySide: true })
    expect(pool.list(projectId)[0]).toMatchObject({ busy: false, sideBySide: true, running: 1 })
    const second = pool.start(workerId, { ...placement, folderId: `ws_${'8'.repeat(32)}` })
    const next = connect(pool, { sideBySide: true })
    await said(next, 'start')
    void second.catch(() => undefined)
    expect(kinds(call).filter((kind) => kind === 'start')).toHaveLength(1)
    const cancel = new AbortController()
    const cancelled = pool.start(workerId, { ...placement, folderId: `ws_${'9'.repeat(32)}` }, { signal: cancel.signal })
    await nextTurn()
    cancel.abort()
    await expect(cancelled).rejects.toThrow('The agent start was cancelled.')
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] })
    try {
      const late = expect(pool.start(workerId, { ...placement, folderId: `ws_${'a'.repeat(32)}` })).rejects.toThrow(
        'The worker didn’t open its next stream in time.',
      )
      await vi.advanceTimersByTimeAsync(10_000)
      await late
    } finally {
      vi.useRealTimers()
    }
  })

  // Its own earlier run there not ended yet: the start waits for it as for a busy worker, never failing on its predecessor.
  it('waits where the ledger has the folder in another run, as for a busy worker', async () => {
    const { pool, outstanding } = home()
    connect(pool)
    outstanding.push({ ...placement, runId: `war_${'2'.repeat(32)}` })
    const error = await pool.start(workerId, placement).catch((refused: unknown) => refused)
    expect(isWorkerBusy(error)).toBe(true)
    expect((error as Error).message).toBe('An earlier run of this task there hasn’t ended yet. It starts once that has.')
  })

  it('sends a set of repositories each with its own folder, and the setup each runs', async () => {
    const second = `ws_${'8'.repeat(32)}`
    const repositories = [
      { folderId, directory: 'app', checkout: checkoutOf(new Uint8Array(4)) },
      { folderId: second, directory: 'lib', checkout: checkoutOf(new Uint8Array(6)) },
    ]
    const setup = { repositories: [{ folderId: second, directory: 'lib', commands: ['make'] }] }
    const { call, process, runId, start } = await starting(
      { repositories, setup },
      { capabilities: [{ projectId, providerId: 'codex', workspaceSets: true, workspaceSetup: true }] },
    )
    expect(start.value.repositories.map((one) => one.directory)).toEqual(['app', 'lib'])
    await vi.waitFor(() => expect(kinds(call).filter((kind) => kind === 'checkout')).toHaveLength(2))
    send(call, {
      case: 'ready',
      value: {
        runId,
        workspacePath,
        setup: { exitCode: 0, repositories: [{ workspaceId: second, exitCode: 0, outputTail: Buffer.from('ok') }] },
      },
    })
    const run = await process
    await expect(run.readPatch(tree, head, `ws_${'7'.repeat(32)}`)).rejects.toThrow('This run does not own that repository.')
  })

  it('is refused where a set’s setup names a repository the task doesn’t have', async () => {
    const { pool } = home()
    connect(pool, { capabilities: [{ projectId, providerId: 'codex', workspaceSets: true, workspaceSetup: true }] })
    const repositories = [
      { folderId, directory: 'app', checkout: checkoutOf(new Uint8Array(4)) },
      { folderId: `ws_${'8'.repeat(32)}`, directory: 'lib', checkout: checkoutOf(new Uint8Array(4)) },
    ]
    const setup = { repositories: [{ folderId: `ws_${'7'.repeat(32)}`, directory: 'x', commands: ['make'] }] }
    await expect(pool.start(workerId, placement, { repositories, setup })).rejects.toThrow(
      'The worker setup does not match its task repositories.',
    )
  })
})

describe('what a worker says of a run', () => {
  it('ends the stream where its readiness can’t be trusted', async () => {
    const refused = async (ready: Record<string, unknown>, options = {}, hello = {}) => {
      const { call, runId, process } = await starting(options, hello)
      send(call, { case: 'ready', value: { runId, workspacePath, ...ready } })
      await expect(process).rejects.toThrow()
      return ended(call)
    }
    const invalid = [{ code: status.INVALID_ARGUMENT, message: 'The worker sent invalid agent readiness.' }]
    expect(await refused({ workspacePath: 'relative/path' })).toEqual(invalid)
    expect(await refused({ workspacePath: '/private/../etc' })).toEqual(invalid)
    expect(await refused({ toolsPort: 4000 })).toEqual(invalid)
    expect(await refused({ setup: { exitCode: 0 } })).toEqual(invalid)
    expect(await refused({ skillsPath: '/tmp/skills' })).toEqual(invalid)
    expect(await refused({ mcpCommands: [{ name: 'bad name', executable: '/bin/x' }] })).toEqual(invalid)
    expect(await refused({ mcpCommands: [{ name: 'inside', executable: `${workspacePath}/bin/x` }] })).toEqual(invalid)
    expect(
      await refused({
        mcpCommands: [
          { name: 'twice', executable: '/bin/x' },
          { name: 'twice', executable: '/bin/y' },
        ],
      }),
    ).toEqual(invalid)
    expect(await refused({ helpers: [{ commandId: `proc_${'7'.repeat(32)}` }] })).toEqual([
      { code: status.INVALID_ARGUMENT, message: 'The worker took up helpers it wasn’t asked to.' },
    ])
  })

  it('ends the stream where it said it resumed a run it was asked to start', async () => {
    const { call, runId, process } = await starting()
    send(call, { case: 'resumed', value: { runId, workspacePath } })
    await expect(process).rejects.toThrow('The worker said it resumed a run it wasn’t asked to take up.')
  })

  it('ends the stream for output before the run is ready, or larger than a frame', async () => {
    const early = await starting()
    send(early.call, { case: 'output', value: { runId: early.runId, data: Buffer.from('early') } })
    expect(ended(early.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent invalid agent output.' }])
    const large = await running()
    send(large.call, { case: 'output', value: { runId: large.runId, data: new Uint8Array(2_049) } })
    expect(ended(large.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent invalid agent output.' }])
    await expect(large.run.exit).rejects.toThrow('The worker sent invalid agent output.')
  })

  it('stops reading the stream while the run’s output isn’t read, and reads it again once it is', async () => {
    const { call, run, runId } = await running()
    // More than the run's output and the stream's buffer hold together.
    for (let at = 0; at < 80; at++) send(call, { case: 'output', value: { runId, data: new Uint8Array(2_048) } })
    expect(call.paused).toBe(true)
    while (run.output.read() !== null);
    await vi.waitFor(() => expect(call.paused).toBe(false))
  })

  it('ends the stream for an outcome that can’t be, or one the ledger no longer has', async () => {
    const invalid = await running()
    exit(invalid.call, invalid.runId, AgentRunOutcome.EXITED)
    expect(ended(invalid.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent an invalid agent outcome.' }])
    const gone = await running()
    gone.outstanding.splice(0)
    Object.assign(gone.ledger, { permitsRun: () => true })
    exit(gone.call, gone.runId, AgentRunOutcome.STOPPED)
    expect(ended(gone.call)).toEqual([{ code: status.FAILED_PRECONDITION, message: 'The agent run is no longer current.' }])
  })
})

describe('a run the worker may still be at', () => {
  it('is reconciled on its next stream: stopped, its end recorded, and the stream let go', async () => {
    const { pool, outstanding, finished } = home()
    const runId = `war_${'2'.repeat(32)}`
    outstanding.push({ ...placement, runId })
    const call = connect(pool)
    expect(last(call, 'reconcile').value).toMatchObject({ runId, workspaceId: folderId })
    expect(pool.list(projectId)[0]).toMatchObject({ busy: true, running: 1 })
    exit(call, runId, AgentRunOutcome.STOPPED)
    expect(finished.map((one) => one.runId)).toEqual([runId])
    expect(call.ended).toBe(true)
  })

  it('isn’t reconciled by a worker that says it may not have stopped it, or says anything else first', async () => {
    const runId = `war_${'2'.repeat(32)}`
    const unconfirmed = home()
    unconfirmed.outstanding.push({ ...placement, runId })
    const call = connect(unconfirmed.pool)
    exit(call, runId, AgentRunOutcome.UNCONFIRMED)
    expect(ended(call)).toEqual([{ code: status.FAILED_PRECONDITION, message: 'The previous agent run has not stopped.' }])
    const other = home()
    other.outstanding.push({ ...placement, runId })
    const second = connect(other.pool)
    send(second, { case: 'output', value: { runId, data: Buffer.from('x') } })
    expect(ended(second)).toEqual([{ code: status.PERMISSION_DENIED, message: 'The worker has not reconciled its previous agent run.' }])
    const finished = home({ finish: () => false })
    finished.outstanding.push({ ...placement, runId })
    const third = connect(finished.pool)
    exit(third, runId, AgentRunOutcome.STOPPED)
    expect(ended(third)).toEqual([{ code: status.FAILED_PRECONDITION, message: 'The previous agent run is no longer current.' }])
  })
})

describe('a run’s changes', () => {
  /** The worker's answer to a request for its changes: their metadata, then each part in frames. */
  const answer = (call: Call, runId: string, patch: Uint8Array, commits: Uint8Array, more: Record<string, unknown> = {}) => {
    send(call, {
      case: 'snapshot',
      value: {
        runId,
        tree,
        head: 'c'.repeat(40),
        size: patch.byteLength,
        sha256: digest(patch),
        commitsSize: commits.byteLength,
        commitsSha256: digest(commits),
        ...more,
      },
    })
    if (patch.byteLength > 0) send(call, { case: 'patch', value: { runId, data: patch } })
    if (commits.byteLength > 0) send(call, { case: 'commits', value: { runId, data: commits } })
  }

  it('come back as the worker sent them, checked against their digests', async () => {
    const { call, run, runId } = await running()
    const reading = run.readPatch(tree, head)
    expect(last(call, 'snapshot').value).toMatchObject({ runId, baseTree: tree, baseHead: head, captureIndex: false })
    await expect(run.readPatch(tree, head)).rejects.toThrow('The worker cannot check that folder now.')
    answer(call, runId, Buffer.from('diff --git'), Buffer.from('commits'))
    const patch = await reading
    expect([readBytes(patch.patch).toString(), readBytes(patch.commits).toString(), patch.head]).toEqual([
      'diff --git',
      'commits',
      'c'.repeat(40),
    ])
    patch.release?.()
  })

  it('leave out what the workspace holds, and come against the head’s tree where the worker says so', async () => {
    const main = 'e'.repeat(40)
    const { call, run, runId } = await running()
    const reading = run.readPatch(tree, head, '', false, [main, main, 'main', 'f'.repeat(64)])
    expect(last(call, 'snapshot').value).toMatchObject({ runId, baseTree: tree, baseHead: head, holds: [main], patchFromHead: true })
    // The workspace holds its head already: no commits come, and its patch is against that head's tree.
    answer(call, runId, Buffer.from('diff --git'), new Uint8Array(), { head: main, patchFromHead: true })
    const patch = await reading
    expect([patch.head, readBytes(patch.commits).byteLength, patch.fromHead]).toEqual([main, 0, true])
    patch.release?.()
    // Asked naming nothing it holds, a new head comes with its commits, and the patch is the base's as an older worker sends it.
    const older = run.readPatch(tree, head)
    expect(last(call, 'snapshot').value).toMatchObject({ holds: [], patchFromHead: true })
    answer(call, runId, Buffer.from('p'), Buffer.from('c'))
    expect((await older).fromHead).toBeUndefined()
    const bare = await running()
    void bare.run.readPatch(tree, head).catch(() => undefined)
    answer(bare.call, bare.runId, Buffer.from('p'), new Uint8Array())
    expect(ended(bare.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent invalid folder transfer metadata.' }])
  })

  it('carry what is staged, where the worker copies it', async () => {
    const { call, run, runId } = await running({}, { capabilities: [{ projectId, providerId: 'codex', workspaceIndex: true }] })
    expect(run.copiesStaging).toBe(true)
    const reading = run.readPatch(tree, head, '', true)
    const staged = Buffer.from('staged')
    answer(call, runId, Buffer.from('p'), Buffer.from('c'), {
      index: { tree: 'f'.repeat(40), size: staged.byteLength, sha256: digest(staged) },
    })
    send(call, { case: 'indexPatch', value: { runId, data: staged } })
    const patch = await reading
    expect(patch.index?.tree).toBe('f'.repeat(40))
    expect(readBytes(patch.index!.patch).toString()).toBe('staged')
    patch.release?.()
  })

  it('aren’t asked of a worker that can’t copy what is staged, or for a base that isn’t a commit', async () => {
    const { run } = await running()
    await expect(run.readPatch(tree, head, '', true)).rejects.toThrow('Update this worker to copy its staged files.')
    await expect(run.readPatch('main', head)).rejects.toThrow('The worker cannot check that folder now.')
    await expect(run.readPatch(tree, head, folderId)).rejects.toThrow('This run does not own that repository.')
  })

  it('stay on the worker where it can’t read them, in its words or in the workspace’s', async () => {
    const { call, run, runId } = await running()
    const reading = run.readPatch(tree, head)
    send(call, { case: 'snapshot', value: { runId, unavailable: true, problem: 'The patch is 5 GB.' } })
    await expect(reading).rejects.toThrow('The patch is 5 GB.')
    const again = run.readPatch(tree, head)
    send(call, { case: 'snapshot', value: { runId, unavailable: true } })
    await expect(again).rejects.toThrow(/^The worker could not read its folder changes\. Where they’re large, update the worker/)
  })

  it('end the stream where the worker says them unasked, for another repository, twice, or wrongly', async () => {
    const unasked = await running()
    answer(unasked.call, unasked.runId, Buffer.from('p'), new Uint8Array())
    expect(ended(unasked.call)).toEqual([{ code: status.FAILED_PRECONDITION, message: 'There is no request for folder changes.' }])
    const elsewhere = await running()
    const reading = elsewhere.run.readPatch(tree, head)
    answer(elsewhere.call, elsewhere.runId, Buffer.from('p'), new Uint8Array(), { workspaceId: folderId })
    await expect(reading).rejects.toThrow('The worker returned changes for a different repository.')
    const invalid = await running()
    void invalid.run.readPatch(tree, head).catch(() => undefined)
    answer(invalid.call, invalid.runId, Buffer.from('p'), new Uint8Array(), { tree: 'main' })
    expect(ended(invalid.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent invalid folder transfer metadata.' }])
    const twice = await running()
    void twice.run.readPatch(tree, head).catch(() => undefined)
    send(twice.call, {
      case: 'snapshot',
      value: {
        runId: twice.runId,
        tree,
        head: 'c'.repeat(40),
        size: 4,
        sha256: digest(Buffer.from('abcd')),
        commitsSha256: digest(Buffer.from('')),
        commitsSize: 1,
      },
    })
    send(twice.call, { case: 'snapshot', value: { runId: twice.runId } })
    expect(ended(twice.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker already sent its patch metadata.' }])
    const wrong = await running()
    const wrongly = wrong.run.readPatch(tree, head)
    void wrongly.catch(() => undefined)
    answer(wrong.call, wrong.runId, Buffer.from('p'), Buffer.from('c'), { sha256: digest(Buffer.from('q')) })
    await vi.waitFor(() =>
      expect(ended(wrong.call)).toEqual([
        { code: status.INVALID_ARGUMENT, message: 'The worker returned the wrong folder transfer digest.' },
      ]),
    )
    const extra = await running()
    void extra.run.readPatch(tree, head).catch(() => undefined)
    send(extra.call, { case: 'patch', value: { runId: extra.runId, data: Buffer.from('p') } })
    expect(ended(extra.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent invalid folder transfer bytes.' }])
  })

  it('aren’t waited for once the run ends', async () => {
    const { call, run, runId } = await running()
    const reading = run.readPatch(tree, head)
    exit(call, runId, AgentRunOutcome.EXITED, { exitCode: 1 })
    await expect(reading).rejects.toThrow('The agent ended before its changes were received.')
  })
})

describe('what a run does in its folder', () => {
  const everything = {
    capabilities: [
      {
        projectId,
        providerId: 'codex',
        fileReads: true,
        fileWrites: true,
        folderFiles: true,
        refPuts: true,
        managedCommands: true,
        managedPreview: true,
        helperAgents: true,
        helperSkillFiles: true,
        helperCheckouts: true,
        terminals: true,
        fileParts: true,
        manyCommands: true,
      },
    ],
  }
  const commandId = `proc_${'7'.repeat(32)}`
  /** The file the workspace last asked the worker of, by the kind of its request. */
  const fileOf = (call: Call, kind: 'fileRequest' | 'filePut' | 'fileList' | 'refsPut') =>
    (last(call, kind).value as { file?: { runId: string; fileId: string } }).file!

  it('reads, writes and lists its files, and brings refs into it, on the run’s stream', async () => {
    const { call, run } = await running({}, everything)
    const reading = run.readFile!('src/a.ts')
    const file = fileOf(call, 'fileRequest')
    send(call, { case: 'fileResult', value: { file, size: 1, sha256: digest(Buffer.from('a')) } })
    send(call, { case: 'fileChunk', value: { file, data: Buffer.from('a') } })
    expect((await reading).bytes.toString()).toBe('a')
    const part = run.readFilePart!('src/a.ts', 0, 1)
    await vi.waitFor(() => expect(fileOf(call, 'fileRequest').fileId).not.toBe(file.fileId))
    const again = fileOf(call, 'fileRequest')
    send(call, { case: 'fileResult', value: { file: again, size: 1, sha256: digest(Buffer.from('a')), total: 9n, version: 'v' } })
    send(call, { case: 'fileChunk', value: { file: again, data: Buffer.from('a') } })
    expect(await part).toMatchObject({ total: 9, version: 'v' })
    const writing = run.writeFile!('.althar/plan.md', Buffer.from('plan'))
    send(call, { case: 'filePutResult', value: { file: fileOf(call, 'filePut') } })
    await writing
    const listing = run.listFiles!('src')
    send(call, { case: 'fileListing', value: { file: fileOf(call, 'fileList'), files: [{ path: 'a.ts', size: 1 }] } })
    expect(await listing).toEqual([{ path: 'a.ts', size: 1 }])
    const bringing = run.bringRefs!([{ name: 'refs/heads/main', commit: head }], {
      size: 1,
      sha256: new Uint8Array(32),
      contents: async function* () {
        yield new Uint8Array(1)
      },
    })
    await said(call, 'refsChunk')
    send(call, { case: 'refsResult', value: { file: fileOf(call, 'refsPut') } })
    await bringing
    const bundle = { size: 1, sha256: new Uint8Array(32), contents: async function* () {} }
    for (const refused of [
      run.readFile!('a', folderId),
      run.readFilePart!('a', 0, 1, folderId),
      run.writeFile!('.althar/a', new Uint8Array(), folderId),
      run.listFiles!('a', folderId),
      run.bringRefs!([], bundle, folderId),
    ])
      await expect(refused).rejects.toThrow('This run does not own that repository.')
  })

  it('ends the stream where the worker answers for files or commands of a run that can’t have them', async () => {
    const file = { runId: '', fileId: 'wfl_1' }
    const refusals: Array<[Parameters<typeof send>[1], string]> = [
      [{ case: 'filePutResult', value: { file } }, 'The worker answered a file the workspace didn’t put.'],
      [{ case: 'refsResult', value: { file } }, 'The worker answered refs the workspace didn’t bring.'],
      [{ case: 'fileListing', value: { file } }, 'There is no active folder for this folder.'],
      [{ case: 'fileResult', value: { file } }, 'There is no active folder for this file.'],
    ]
    for (const [frame, message] of refusals) {
      const { call } = await running()
      send(call, frame)
      expect(ended(call).map((one) => one.message)).toEqual([message])
    }
    const call = connect(home().pool)
    send(call, { case: 'managedReady', value: { runId: '', commandId } })
    expect(ended(call).map((one) => one.message)).toEqual(['There is no active worker folder for this command.'])
  })

  it('runs the project’s commands, helpers and terminals, and previews a port a command serves', async () => {
    const { call, run, runId } = await running({}, everything)
    const ref = { runId, commandId }
    const starting = run.startCommand({ id: commandId, directory: 'app', command: 'bun dev', output: () => undefined })
    await said(call, 'managedStart')
    send(call, { case: 'managedReady', value: ref })
    const command = await starting
    const opening = command.preview!(3000)
    expect((await said(call, 'previewOpen')).value).toMatchObject({ port: 3000, managed: ref })
    send(call, { case: 'managedExit', value: { managed: ref, outcome: AgentRunOutcome.EXITED, exitCode: 0 } })
    await expect(opening).rejects.toThrow('This worker preview has ended.')
    const helper = `proc_${'8'.repeat(32)}`
    const helping = run.startHelper!({
      id: helper,
      directory: 'app',
      providerId: 'codex',
      skills: [{ path: 's/SKILL.md', data: Buffer.from('# S'), executable: false }],
      checkout: checkoutOf(Buffer.from('bundle')),
      output: () => undefined,
    })
    await said(call, 'helperSkillsChunk')
    send(call, { case: 'managedReady', value: { runId, commandId: helper } })
    expect(await helping).toMatchObject({
      skillsPath: `/private/worker/workspaces/.${runId}-${helper}.skills`,
      checkoutPath: `/private/worker/workspaces/${runId}-${helper}`,
    })
    const plain = `proc_${'9'.repeat(32)}`
    const helpingPlain = run.startHelper!({ id: plain, directory: 'app', providerId: 'codex', output: () => undefined })
    send(call, { case: 'managedReady', value: { runId, commandId: plain } })
    expect((await helpingPlain).skillsPath).toBeUndefined()
    const terminal = `proc_${'a'.repeat(32)}`
    const opened = run.startTerminal!({
      id: terminal,
      directory: 'app',
      cols: 80,
      rows: 24,
      output: () => undefined,
      front: () => undefined,
    })
    send(call, { case: 'managedReady', value: { runId, commandId: terminal } })
    await opened
    await expect(
      run.startHelper!({ id: `proc_${'b'.repeat(32)}`, directory: 'app', providerId: 'claude-code', output: () => undefined }),
    ).rejects.toThrow('This worker doesn’t have the helper’s agent for this project.')
    expect(ended(call)).toEqual([])
  })
})
