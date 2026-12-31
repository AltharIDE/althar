import { status } from '@grpc/grpc-js'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { AgentRunOutcome } from '../../src/index.ts'
import {
  Call,
  connect,
  current,
  ended,
  frames,
  helloOf,
  home,
  workspaceId,
  kinds,
  last,
  projectId,
  send,
  workerId,
  folderId,
  type Hello,
} from './worker.ts'

/*
 * A worker of version 2 and its home: its streams share one connection, which one heartbeat keeps, on the stream that
 * waits for work. Its runs are its own: a stream that ends, or a connection that goes quiet, ends none of them, nor
 * their commands and terminals. The worker's next connection says which it kept, and the workspace takes each up again there,
 * where it was.
 */

const capabilities = [
  {
    projectId,
    providerId: 'claude-code',
    folderRuns: true,
    fileWrites: true,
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

/** A workspace with a worker of version 2, a task's folder open there on a stream of its own, and the stream waiting beside it. */
const openFolder = async () => {
  const opened = home()
  const lost: Array<string> = []
  opened.pool.keepRuns({ wants: () => undefined, taken: () => undefined, lost: (_worker, runId) => void lost.push(runId) })
  const run = stream(opened.pool)
  const opening = opened.pool.start(workerId, { projectId, providerId: '', folderId })
  await settle()
  const { runId } = last(run, 'start').value
  send(run, { case: 'ready', value: { runId, workspacePath: '/private/worker/workspace' } })
  const folder = await opening
  // The worker opens the next to wait for work, on the same connection.
  const waiting = stream(opened.pool)
  return { ...opened, folder, runId, run, waiting, lost }
}

/** So many commands' or terminals' ids, in order. */
const many = (count: number) => Array.from({ length: count }, (_, at) => `proc_${(at + 1).toString(16).padStart(32, '0')}`)

/** Commands started in a folder, each confirmed by the worker on its stream. */
const startCommands = (folder: Awaited<ReturnType<typeof openFolder>>['folder'], run: Call, runId: string, ids: ReadonlyArray<string>) =>
  Promise.all(
    ids.map(async (id) => {
      const starting = folder.startCommand({ id, directory: '', command: 'bun run dev', output: () => undefined })
      await settle()
      send(run, { case: 'managedReady', value: { runId, commandId: id } })
      return starting
    }),
  )

/**
 * A stream whose worker reads what the workspace writes only as fast as the test says: each frame stays in gRPC's hands, unread,
 * until the worker reads it (`readAll`).
 */
const slowly = (call: Call) => {
  const unread: Array<() => void> = []
  call.write = (bytes: Buffer, done?: (error?: Error | null) => void) => {
    call.written.push(bytes)
    call.writableLength++
    unread.push(() => {
      call.writableLength--
      done?.()
    })
    return true
  }
  return {
    unread: () => unread.length,
    readAll: async () => {
      while (unread.length > 0) {
        unread.shift()!()
        await settle()
      }
    },
  }
}

/** The commands whose ends the workspace said it has, on a stream, in order. */
const acknowledged = (call: Call) => frames(call).flatMap((frame) => (frame.case === 'managedEnded' ? [frame.value.commandId] : []))

/** What the workspace sent a command of the run on a stream, as text. */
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
    await expect(pool.start(workerId, { projectId, providerId: 'claude-code', folderId })).rejects.toThrow(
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

    // Its next connection says it kept the folder: both are taken up, from what the workspace has of what they printed.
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

    // Each ends as the worker says, on the stream that has it now; the workspace says it has the end, which the worker keeps
    // until then.
    send(next, { case: 'managedExit', value: { managed: { runId, commandId: command }, outcome: AgentRunOutcome.EXITED, exitCode: 0 } })
    await expect(server.exit).resolves.toMatchObject({ outcome: AgentRunOutcome.EXITED, exitCode: 0 })
    expect(last(next, 'managedEnded').value).toMatchObject({ runId, commandId: command })
    const closing = shell.stop()
    expect(last(next, 'managedStop').value.commandId).toBe(terminal)
    // Stopping, and then stopped, it is sized no more.
    const sized = frames(next).length
    shell.resize(100, 30)
    send(next, { case: 'managedExit', value: { managed: { runId, commandId: terminal }, outcome: AgentRunOutcome.STOPPED } })
    await closing
    shell.resize(90, 20)
    expect(kinds(next).slice(sized)).toEqual(['managedEnded'])
  })

  it('ends as its worker says on the connection that took it up, what the workspace was given of it ending with it', async () => {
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
    // A port there is: the workspace asks the worker for it, until it is closed.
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

  it('is asked for on the worker’s next stream though its hello, said as the folder’s stream let go, didn’t name it', async () => {
    const { pool, folder, runId, run, waiting, lost } = await openFolder()
    // The workspace hears the folder's stream end before the worker's next hello, which the worker said just before it kept the
    // folder: it names nothing kept. The workspace asks for the folder all the same, rather than reconcile it, and the worker,
    // which keeps it, takes it up; nothing of it is said lost.
    run.emit('close')
    const next = stream(pool, {
      moreDetached: true,
      readiness: { sandboxStarts: true, agents: [{ providerId: 'claude-code', starts: true }] },
    })
    const asked = [waiting, next].filter((call) => kinds(call).includes('resume'))
    expect(asked).toHaveLength(1)
    expect([waiting, next].flatMap((call) => kinds(call))).not.toContain('reconcile')
    send(asked[0]!, { case: 'resumed', value: { runId, workspacePath: '/private/worker/workspace' } })
    expect(folder.away?.()).toBe(false)
    expect(folder.ownsRun()).toBe(true)
    expect(lost).toEqual([])
    expect(pool.list(projectId)[0]).toMatchObject({ readiness: { sandbox: { starts: true } } })
  })

  it('ends once its worker says it no longer has it, never because a hello left it out', async () => {
    const { pool, folder, runId, run, lost } = await openFolder()
    run.emit('close')
    const next = stream(pool, { connectionId: otherConnection })
    expect(last(next, 'resume').value.runId).toBe(runId)
    expect([folder.away?.(), lost]).toEqual([true, []])
    // Asked for it, the worker says how it ended, as after it restarted: that is the folder's end.
    send(next, { case: 'exit', value: { runId, outcome: AgentRunOutcome.STOPPED } })
    await expect(folder.exit).resolves.toMatchObject({ outcome: AgentRunOutcome.STOPPED })
  })

  it('takes up more commands than a frame names, a frame of them at a time either way', async () => {
    const { pool, folder, runId, run } = await openFolder()
    const ids = Array.from({ length: 70 }, (_, at) => `proc_${(at + 1).toString(16).padStart(32, '0')}`)
    const said = new Map<string, string>()
    const servers = await Promise.all(
      ids.map(async (id) => {
        const starting = folder.startCommand({
          id,
          directory: '',
          command: 'bun run dev',
          output: (bytes) => void said.set(id, (said.get(id) ?? '') + Buffer.from(bytes).toString()),
        })
        await settle()
        send(run, { case: 'managedReady', value: { runId, commandId: id } })
        return starting
      }),
    )
    run.emit('close')
    const next = stream(pool, { connectionId: otherConnection, detachedRuns: [runId] })
    const asked = frames(next).flatMap((frame) => (frame.case === 'resume' ? [frame.value] : []))
    expect(asked.map(({ helpers, more }) => [helpers.length, more])).toEqual([
      [64, true],
      [6, false],
    ])
    expect(asked.flatMap(({ helpers }) => helpers.map(({ commandId }) => commandId))).toEqual(ids)
    // The worker's answer comes the same way, the rest of what it says with the last.
    const tookUp = ids.map((commandId) => ({ commandId, inputReceived: 0n }))
    send(next, { case: 'resumed', value: { runId, helpers: tookUp.slice(0, 32), moreHelpers: true } })
    send(next, { case: 'resumed', value: { runId, helpers: tookUp.slice(32, 64), moreHelpers: true } })
    expect(folder.away?.()).toBe(true)
    send(next, { case: 'resumed', value: { runId, workspacePath: '/private/worker/workspace', helpers: tookUp.slice(64) } })
    expect(folder.away?.()).toBe(false)
    // Every one goes on: the first and the last say more, and none ended.
    send(next, { case: 'managedOutput', value: { managed: { runId, commandId: ids[0]! }, data: Buffer.from('first') } })
    send(next, { case: 'managedOutput', value: { managed: { runId, commandId: ids[69]! }, data: Buffer.from('last') } })
    expect([said.get(ids[0]!), said.get(ids[69]!)]).toEqual(['first', 'last'])
    let ended = 0
    for (const server of servers) void server.exit.finally(() => void ended++)
    await settle()
    expect(ended).toBe(0)
  })

  it('takes up a folder with more terminals than a stream holds unread, each frame of the workspace’s waiting its turn', async () => {
    const { pool, folder, runId, run } = await openFolder()
    const ids = many(20)
    await Promise.all(
      ids.map(async (id) => {
        const opening = folder.startTerminal!({ id, directory: '', cols: 80, rows: 24, output: () => undefined, front: () => undefined })
        await settle()
        send(run, { case: 'managedReady', value: { runId, commandId: id } })
        return opening
      }),
    )
    run.emit('close')
    // Its next stream, which the worker reads only so fast: taking the folder up, the workspace says each terminal's size and
    // flow again, more frames than gRPC holds unread, and the rest wait their turn rather than end the stream.
    const next = new Call()
    const reading = slowly(next)
    pool.connect(next as never, workspaceId, () => workerId)
    send(next, helloOf({ ...current, capabilities, connectionId: otherConnection, detachedRuns: [runId] }))
    const tookUp = ids.map((commandId) => ({ commandId, inputReceived: 0n }))
    send(next, { case: 'resumed', value: { runId, workspacePath: '/private/worker/workspace', helpers: tookUp } })
    expect(folder.away?.()).toBe(false)
    expect(reading.unread()).toBe(16)
    await reading.readAll()
    expect(frames(next).flatMap((frame) => (frame.case === 'terminalSize' ? [frame.value.managed?.commandId] : []))).toEqual(ids)
    expect(ended(next)).toEqual([])
  })

  it('sends what waits its turn before its stream ends, and drops it where the stream is gone', async () => {
    const { folder, runId, run } = await openFolder()
    const ids = many(40)
    await startCommands(folder, run, runId, ids)
    const reading = slowly(run)
    // Each ends at once, as a folder's do as it stops: the workspace says it has each, most of them waiting their turn.
    for (const commandId of ids)
      send(run, { case: 'managedExit', value: { managed: { runId, commandId }, outcome: AgentRunOutcome.STOPPED } })
    await settle()
    expect([acknowledged(run).length, reading.unread()]).toEqual([16, 16])
    // The folder ends there: what waits goes before its stream ends.
    send(run, { case: 'exit', value: { runId, outcome: AgentRunOutcome.STOPPED } })
    await expect(folder.exit).resolves.toMatchObject({ outcome: AgentRunOutcome.STOPPED })
    expect([acknowledged(run), run.ended]).toEqual([ids, true])

    // Where the stream is gone, what waits has nowhere to go.
    const other = await openFolder()
    await startCommands(other.folder, other.run, other.runId, ids)
    slowly(other.run)
    for (const commandId of ids)
      send(other.run, { case: 'managedExit', value: { managed: { runId: other.runId, commandId }, outcome: AgentRunOutcome.STOPPED } })
    Object.assign(other.run, { writable: false })
    other.run.emit('close')
    await settle()
    expect(acknowledged(other.run)).toEqual(ids.slice(0, 16))
    expect(other.folder.away?.()).toBe(true)
  })

  it('ends a stream whose worker reads none of what the workspace sends', async () => {
    const { folder, runId, run } = await openFolder()
    const opening = folder.startTerminal!({
      id: terminal,
      directory: '',
      cols: 80,
      rows: 24,
      output: () => undefined,
      front: () => undefined,
    })
    await settle()
    send(run, { case: 'managedReady', value: { runId, commandId: terminal } })
    const shell = await opening
    slowly(run)
    for (let at = 0; at < 600; at++) shell.resize(80 + (at % 2), 24)
    expect(ended(run)).toEqual([{ code: status.RESOURCE_EXHAUSTED, message: 'The worker is not reading its messages.' }])
  })

  it('sends a file larger than what may wait unread a frame at a time, as its worker reads it', async () => {
    const { folder, runId, run } = await openFolder()
    const reading = slowly(run)
    const bytes = new Uint8Array(3 * 1024 * 1024)
    const writing = folder.writeFile!('.althar/canvases/large.json', bytes)
    await settle()
    expect(ended(run)).toEqual([])
    await reading.readAll()
    const chunks = frames(run).flatMap((frame) => (frame.case === 'filePutChunk' ? [frame.value.data.byteLength] : []))
    expect(chunks.reduce((sum, one) => sum + one, 0)).toBe(bytes.byteLength)
    const { file } = last(run, 'filePut').value
    send(run, { case: 'filePutResult', value: { file: { runId, fileId: file?.fileId ?? '' } } })
    await writing
  })

  it('refuses an answer that takes up more of them than it was asked for', async () => {
    const { pool, folder, runId, run } = await openFolder()
    const starting = folder.startCommand({ id: command, directory: '', command: 'bun run dev', output: () => undefined })
    send(run, { case: 'managedReady', value: { runId, commandId: command } })
    await starting
    run.emit('close')
    const next = stream(pool, { connectionId: otherConnection, detachedRuns: [runId] })
    const twice = { commandId: command, inputReceived: 0n }
    send(next, { case: 'resumed', value: { runId, helpers: [twice, twice], moreHelpers: true } })
    expect(ended(next)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker took up helpers it wasn’t asked to.' }])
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
