import { status } from '@grpc/grpc-js'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { AgentRunOutcome } from '../../src/index.ts'
import {
  connect,
  current,
  ended,
  frames,
  home,
  kinds,
  last,
  projectId,
  send,
  workerId,
  workspaceId,
  type Call,
  type Hello,
} from './worker.ts'

/*
 * A worker of version 2 and its home: its streams share one connection, which one heartbeat keeps, on the stream that
 * waits for work. Its runs are its own: a stream that ends, or a connection that goes quiet, ends none of them, nor
 * their commands and terminals. The worker's next connection says which it kept, and the home takes each up again there,
 * where it was.
 */

const capabilities = [
  {
    projectId,
    providerId: 'claude-code',
    folderRuns: true,
    keptHelpers: true,
    managedCommands: true,
    managedPreview: true,
    helperAgents: true,
    manyCommands: true,
    terminals: true,
  },
]
const otherConnection = `wcn_${'8'.repeat(32)}`
const command = `proc_${'a'.repeat(32)}`
const terminal = `proc_${'b'.repeat(32)}`

/** Lets what is under way settle: a start finds its stream, a send its frame. */
const settle = async () => {
  for (let turn = 0; turn < 20; turn++) await Promise.resolve()
}

/** A stream of the worker's on its connection, its hello said. */
const stream = (pool: ReturnType<typeof home>['pool'], given: Hello = {}) => connect(pool, { ...current, capabilities, ...given })

/** A home with a worker of version 2, a task's folder open there on a stream of its own, and the stream waiting beside it. */
const openFolder = async () => {
  const opened = home()
  const lost: Array<string> = []
  opened.pool.keepRuns({ wants: () => undefined, taken: () => undefined, lost: (_worker, runId) => void lost.push(runId) })
  const run = stream(opened.pool)
  const opening = opened.pool.start(workerId, { projectId, providerId: '', workspaceId })
  await settle()
  const { runId } = last(run, 'start').value
  send(run, { case: 'ready', value: { runId, workspacePath: '/private/worker/workspace' } })
  const folder = await opening
  // The worker opens the next to wait for work, on the same connection.
  const waiting = stream(opened.pool)
  return { ...opened, folder, runId, run, waiting, lost }
}

/** What the home sent a command of the run on a stream, as text. */
const typed = (call: Call, commandId: string) =>
  frames(call)
    .flatMap((frame) =>
      frame.case === 'helperInput' && frame.value.managed?.commandId === commandId ? [Buffer.from(frame.value.data).toString()] : [],
    )
    .join('')

afterEach(() => void vi.useRealTimers())

describe('a worker’s connection', () => {
  it('is kept by one heartbeat, on the stream that waits for work, every stream on it with it', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const { folder, run, waiting } = await openFolder()
    // Its run's stream says nothing of its own for long after a stream's lease would have run out.
    for (let sequence = 1; sequence <= 40; sequence++) {
      vi.advanceTimersByTime(1_000)
      send(waiting, { case: 'heartbeat', value: { sequence } })
    }
    expect([ended(run), ended(waiting)]).toEqual([[], []])
    expect(folder.away?.()).toBe(false)
    // Quiet, it is gone, every stream on it with it; the folder is the worker's, and waits for it to connect again.
    vi.advanceTimersByTime(15_000)
    const quiet = [{ code: status.UNAVAILABLE, message: 'The worker’s connection went quiet.' }]
    expect([ended(run), ended(waiting)]).toEqual([quiet, quiet])
    expect(folder.away?.()).toBe(true)
    let settled = false
    void folder.exit.finally(() => (settled = true))
    await Promise.resolve()
    expect(settled).toBe(false)
  })

  it('gives way to the worker’s next, which takes up again what it kept from the older, never saying it gone', async () => {
    const { pool, folder, runId, run, waiting, connections, lost } = await openFolder()
    // The worker gave its connection up and dialled another: its older streams end, and the folder is held for it.
    const next = stream(pool, { connectionId: otherConnection, detachedRuns: [runId] })
    const given = [{ code: status.UNAVAILABLE, message: 'The worker connected again.' }]
    expect([ended(run), ended(waiting), ended(next)]).toEqual([given, given, []])
    expect(last(next, 'resume').value).toMatchObject({ runId, helpers: [] })
    send(next, { case: 'resumed', value: { runId, workspacePath: '/private/worker/workspace' } })
    expect(folder.away?.()).toBe(false)
    expect(folder.ownsRun()).toBe(true)
    expect([connections, lost]).toEqual([[['connected', workerId]], []])
    // Its streams on the newer connection are what its heartbeat keeps now: one more there doesn't end any.
    stream(pool, { connectionId: otherConnection })
    expect(ended(next)).toEqual([])
  })

  it('runs only a task’s folder, its agents beside it as helpers', async () => {
    const { pool } = home()
    stream(pool)
    await expect(pool.start(workerId, { projectId, providerId: 'claude-code', workspaceId })).rejects.toThrow(
      'This worker runs a task’s agents only as helpers in its folder.',
    )
  })
})

describe('a task’s folder on a worker of version 2', () => {
  it('keeps its commands and terminals through a dropped connection, and takes them up again where they were', async () => {
    const { pool, folder, runId, run } = await openFolder()
    const built: Array<string> = []
    const shown: Array<string> = []
    const fronts: Array<string> = []
    const starting = folder.startCommand({
      id: command,
      directory: '',
      command: 'bun run dev',
      output: (bytes) => void built.push(Buffer.from(bytes).toString()),
    })
    send(run, { case: 'managedReady', value: { runId, commandId: command } })
    const server = await starting
    const opening = folder.startTerminal!({
      id: terminal,
      directory: '',
      cols: 80,
      rows: 24,
      output: (bytes) => void shown.push(Buffer.from(bytes).toString()),
      front: (name) => void fronts.push(name),
    })
    await settle()
    expect(last(run, 'terminalStart').value.managed?.commandId).toBe(terminal)
    send(run, { case: 'managedReady', value: { runId, commandId: terminal } })
    const shell = await opening
    send(run, { case: 'managedOutput', value: { managed: { runId, commandId: command }, data: Buffer.from('building…') } })
    send(run, { case: 'managedOutput', value: { managed: { runId, commandId: terminal }, data: Buffer.from('$ ') } })
    send(run, { case: 'terminalFront', value: { managed: { runId, commandId: terminal }, name: 'zsh' } })
    let over = false
    void Promise.race([server.exit, shell.exit]).finally(() => (over = true))

    // The connection drops. Neither ends: what the terminal is typed, and how large it is, wait for the worker.
    run.emit('close')
    expect(folder.away?.()).toBe(true)
    await expect(server.preview!(3000)).rejects.toThrow('isn’t connected now')
    shell.resize(120, 40)
    await shell.write(Buffer.from('ls\n'))
    await Promise.resolve()
    expect(over).toBe(false)

    // Its next connection says it kept the folder: both are taken up, from what the home has of what they printed.
    const next = stream(pool, { connectionId: otherConnection, detachedRuns: [runId] })
    expect(last(next, 'resume').value.helpers).toMatchObject([
      { commandId: command, outputReceived: BigInt(Buffer.byteLength('building…')) },
      { commandId: terminal, outputReceived: 2n },
    ])
    send(next, {
      case: 'resumed',
      value: {
        runId,
        workspacePath: '/private/worker/workspace',
        helpers: [
          { commandId: command, inputReceived: 0n },
          { commandId: terminal, inputReceived: 0n },
        ],
      },
    })
    // The terminal hears its size again, and what was typed meanwhile.
    expect(last(next, 'terminalSize').value).toMatchObject({ cols: 120, rows: 40 })
    expect(last(next, 'terminalFlow').value.paused).toBe(false)
    await settle()
    expect(typed(next, terminal)).toBe('ls\n')
    send(next, { case: 'terminalFront', value: { managed: { runId, commandId: terminal }, name: 'ls' } })
    send(next, { case: 'managedOutput', value: { managed: { runId, commandId: command }, data: Buffer.from(' ready') } })
    expect([built.join(''), shown.join(''), fronts]).toEqual(['building… ready', '$ ', ['zsh', 'ls']])
    shell.hold(true)
    expect(last(next, 'terminalFlow').value.paused).toBe(true)

    // Each ends as the worker says, on the stream that has it now.
    send(next, { case: 'managedExit', value: { managed: { runId, commandId: command }, outcome: AgentRunOutcome.EXITED, exitCode: 0 } })
    await expect(server.exit).resolves.toMatchObject({ outcome: AgentRunOutcome.EXITED, exitCode: 0 })
    const closing = shell.stop()
    expect(last(next, 'managedStop').value.commandId).toBe(terminal)
    // Stopping, and then stopped, it is sized no more.
    const sized = frames(next).length
    shell.resize(100, 30)
    send(next, { case: 'managedExit', value: { managed: { runId, commandId: terminal }, outcome: AgentRunOutcome.STOPPED } })
    await closing
    shell.resize(90, 20)
    expect(frames(next)).toHaveLength(sized)
  })

  it('ends as its worker says on the connection that took it up, what the home was given of it ending with it', async () => {
    const { pool, folder, runId, run } = await openFolder()
    run.emit('close')
    const next = stream(pool, { connectionId: otherConnection, detachedRuns: [runId] })
    send(next, { case: 'resumed', value: { runId, workspacePath: '/private/worker/workspace' } })
    send(next, { case: 'exit', value: { runId, outcome: AgentRunOutcome.EXITED, exitCode: 0 } })
    await expect(folder.exit).resolves.toMatchObject({ outcome: AgentRunOutcome.EXITED, exitCode: 0 })
    expect(folder.output.writableEnded).toBe(true)
    expect(folder.ownsRun()).toBe(false)
  })

  it('opens a kept command’s preview only on a port there is, and says once it has stopped', async () => {
    const { folder, runId, run } = await openFolder()
    const starting = folder.startCommand({ id: command, directory: '', command: 'bun run dev', output: () => undefined })
    send(run, { case: 'managedReady', value: { runId, commandId: command } })
    const server = await starting
    for (const port of [0, 65_536, 1.5]) await expect(server.preview!(port)).rejects.toThrow('Choose a valid worker preview port.')
    // A port there is: the home asks the worker for it, until it is closed.
    const closing = new AbortController()
    const opening = server.preview!(3000, closing.signal)
    await settle()
    expect(last(run, 'previewOpen').value).toMatchObject({ managed: { commandId: command }, port: 3000 })
    closing.abort()
    await expect(opening).rejects.toThrow('The worker preview was closed.')
    // Asked to stop twice, it is stopped once; then it has no preview to give.
    const stopping = server.stop()
    void server.stop().catch(() => undefined)
    expect(frames(run).filter((frame) => frame.case === 'managedStop')).toHaveLength(1)
    send(run, { case: 'managedExit', value: { managed: { runId, commandId: command }, outcome: AgentRunOutcome.STOPPED } })
    await stopping
    await expect(server.preview!(3000)).rejects.toThrow('The command has stopped.')
  })

  it('waits for a later hello to name it while the worker says it keeps more than its hello names', async () => {
    const { pool, folder, runId, run, lost } = await openFolder()
    run.emit('close')
    const next = stream(pool, {
      connectionId: otherConnection,
      moreDetached: true,
      readiness: { sandboxStarts: true, agents: [{ providerId: 'claude-code', starts: true }] },
    })
    expect(kinds(next)).not.toContain('resume')
    expect(kinds(next)).not.toContain('reconcile')
    expect(folder.away?.()).toBe(true)
    expect(pool.list(projectId)[0]).toMatchObject({ readiness: { sandbox: { starts: true } } })
    // The next stream on the connection names it: taken up there, never said lost.
    const named = stream(pool, { connectionId: otherConnection, detachedRuns: [runId] })
    expect([next, named].flatMap((call) => frames(call).filter((frame) => frame.case === 'resume'))).toMatchObject([{ value: { runId } }])
    expect(lost).toEqual([])
  })

  it('loses a command the worker came back without, saying so', async () => {
    const { pool, folder, runId, run } = await openFolder()
    const starting = folder.startCommand({ id: command, directory: '', command: 'bun run dev', output: () => undefined })
    send(run, { case: 'managedReady', value: { runId, commandId: command } })
    const server = await starting
    run.emit('close')
    const next = stream(pool, { connectionId: otherConnection, detachedRuns: [runId] })
    send(next, { case: 'resumed', value: { runId, workspacePath: '/private/worker/workspace' } })
    await expect(server.exit).rejects.toThrow('The worker came back without this agent')
  })
})
