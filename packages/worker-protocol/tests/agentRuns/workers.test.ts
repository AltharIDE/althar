import { status } from '@grpc/grpc-js'
import { describe, expect, it, vi } from 'vitest'

import { ANY_PROJECT, makeAgentWorkerPool, unreadyOf } from '../../src/agentRuns/agentRuns.ts'
import { WORKER_VERSION_REFUSED } from '../../src/handshake/handshake.ts'
import {
  Call,
  connect,
  connectionId,
  current,
  ended,
  home,
  workspaceId,
  kinds,
  last,
  memoryLedger,
  projectId,
  send,
  workerId,
  type Hello,
} from './worker.ts'

/*
 * A worker as its home's pool knows it: its stream opens with a hello that says what it runs and what it is, the workspace
 * answers, lists it for the projects it may work on, and hears from it every few seconds. A hello the workspace can't trust,
 * from a certificate it didn't enroll or with words it can't keep, ends the stream with why; nothing else does.
 */

const otherProject = `proj_${'9'.repeat(32)}`
const capacity = { platform: 'linux', architecture: 'arm64', cpuCores: 8, freeMemoryMib: 4096, freeDiskMib: 20_000, totalMemoryMib: 16_384 }

describe('a worker’s hello', () => {
  it('is answered, and lists the worker for its projects with what it said of itself', () => {
    const { pool, connections } = home()
    const call = connect(pool, {
      ...current,
      capabilities: [
        { projectId, providerId: 'codex' },
        { projectId: otherProject, providerId: 'claude-code' },
      ],
      capacity,
      reportsSignIn: true,
      signedIn: ['codex', 'codex'],
      release: '0.10.1',
      updatesOnRequest: true,
    })
    // Its runs have no lease: they're its own.
    expect(last(call, 'hello').value).toMatchObject({ homeId: workspaceId, workerId, version: 2, leaseMs: 0, keepsHelpers: true })
    expect(connections).toEqual([['connected', workerId]])
    expect(pool.list(projectId)).toEqual([
      {
        workerId,
        signedIn: ['codex'],
        capabilities: [expect.objectContaining({ projectId, providerId: 'codex' })],
        busy: false,
        sideBySide: true,
        running: 0,
        capacity,
      },
    ])
    expect(pool.connected()).toEqual([
      {
        workerId,
        signedIn: ['codex'],
        release: '0.10.1',
        updatesOnRequest: true,
        capabilities: [
          { projectId, providerId: 'codex' },
          { projectId: otherProject, providerId: 'claude-code' },
        ],
        busy: false,
        sideBySide: true,
        running: 0,
        capacity,
      },
    ])
    expect(ended(call)).toEqual([])
  })

  it('offers a worker its home set up for any project the workspace grants it', () => {
    const { pool } = home({ permits: (_worker, project) => project === otherProject })
    connect(pool, { anyProject: true, capabilities: [{ projectId: ANY_PROJECT, providerId: 'codex' }] })
    expect(pool.list(otherProject).map((one) => one.capabilities)).toEqual([[expect.objectContaining({ projectId: otherProject })]])
    expect(pool.list(projectId)).toEqual([])
    expect(pool.connected()[0]).toMatchObject({ anyProject: true })
  })

  it('keeps no capacity a worker says it has that can’t be', () => {
    const { pool } = home()
    connect(pool, { capacity: { ...capacity, platform: 'plan9' } })
    expect(pool.list(projectId)[0]).not.toHaveProperty('capacity')
  })

  it('says an older worker whose account another workspace holds is busy, for its lease', () => {
    const { pool } = home()
    connect(pool, { capacity: { ...capacity, accountReserved: true } })
    expect(pool.list(projectId)[0]?.busy).toBe(true)
  })

  it('is refused for what the workspace can’t trust, saying why', () => {
    const refused = (hello: Hello, enrolled: () => string | undefined = () => workerId) => {
      const { pool, connections } = home()
      const call = connect(pool, hello, enrolled)
      expect(connections).toEqual([])
      expect(pool.connected()).toEqual([])
      return ended(call)
    }
    const identity = [{ code: status.PERMISSION_DENIED, message: 'The worker identity did not match.' }]
    const invalid = [{ code: status.INVALID_ARGUMENT, message: 'The worker sent invalid agent capabilities.' }]
    expect(refused({}, () => undefined)).toEqual([{ code: status.UNAUTHENTICATED, message: 'The worker certificate is not enrolled.' }])
    expect(refused({ workerId: `wrk_${'8'.repeat(32)}` })).toEqual(identity)
    // A worker ahead of its home is told the workspace is the one to update (versions.test.ts says the rest).
    expect(refused({ version: 3 })).toEqual([{ code: status.PERMISSION_DENIED, message: WORKER_VERSION_REFUSED.workspace }])
    // From version 2 it names its connection, as no older one does.
    expect(refused({ ...current, connectionId: 'wcn_1' })).toEqual(invalid)
    expect(refused({ connectionId })).toEqual(invalid)
    expect(refused({ capabilities: [] })).toEqual(invalid)
    expect(
      refused({
        capabilities: [
          { projectId, providerId: 'codex' },
          { projectId, providerId: 'codex' },
        ],
      }),
    ).toEqual(invalid)
    expect(refused({ capabilities: [{ projectId: 'proj_1', providerId: 'codex' }] })).toEqual(invalid)
    expect(refused({ capabilities: [{ projectId: ANY_PROJECT, providerId: 'codex' }] })).toEqual(invalid)
    expect(refused({ capabilities: [{ projectId, providerId: 'Codex' }] })).toEqual(invalid)
    expect(refused({ signedIn: ['Codex'] })).toEqual(invalid)
    expect(refused({ release: 'x'.repeat(65) })).toEqual(invalid)
    expect(refused({ histories: [{ projectId, commits: ['not a commit'] }] })).toEqual(invalid)
    expect(
      refused({
        histories: [
          { projectId, commits: [] },
          { projectId, commits: [] },
        ],
      }),
    ).toEqual(invalid)
    expect(refused({ detachedRuns: ['war_1'] })).toEqual(invalid)
    expect(refused({ journalId: 'wjn_1' })).toEqual([
      { code: status.PERMISSION_DENIED, message: 'The worker does not have its enrolled execution journal.' },
    ])
  })

  it('is refused where the ledger has the worker on another journal', () => {
    const { pool } = home({ bind: () => false })
    expect(ended(connect(pool))).toEqual([
      { code: status.PERMISSION_DENIED, message: 'The worker does not have its enrolled execution journal.' },
    ])
  })

  it('must come first', () => {
    const { pool } = home()
    const call = new Call()
    pool.connect(call as never, workspaceId, () => workerId)
    send(call, { case: 'heartbeat', value: { sequence: 1 } })
    expect(ended(call)).toEqual([{ code: status.PERMISSION_DENIED, message: 'The worker identity did not match.' }])
  })

  it('opens one stream for an older worker, and one beside each at work for one that runs tasks side by side', () => {
    const older = home()
    connect(older.pool)
    expect(ended(connect(older.pool))).toEqual([{ code: status.ALREADY_EXISTS, message: 'This worker already has an agent stream.' }])
    const newer = home()
    connect(newer.pool, { sideBySide: true })
    expect(ended(connect(newer.pool, { sideBySide: true }))).toEqual([])
    expect(newer.pool.list(projectId)).toMatchObject([{ sideBySide: true, running: 0, busy: false }])
  })
})

describe('a worker’s stream', () => {
  it('ends where its certificate is no longer this worker’s', () => {
    const { pool } = home()
    let enrolled: string | undefined = workerId
    const call = connect(pool, {}, () => enrolled)
    enrolled = undefined
    send(call, { case: 'heartbeat', value: { sequence: 1 } })
    expect(ended(call)).toEqual([{ code: status.UNAUTHENTICATED, message: 'The worker certificate is not enrolled.' }])
  })

  it('answers each heartbeat in order, and keeps what it says of who is signed in, its check and its capacity', () => {
    const { pool } = home()
    const call = connect(pool)
    send(call, {
      case: 'heartbeat',
      value: {
        sequence: 1,
        reportsSignIn: true,
        signedIn: ['claude-code'],
        readiness: { sandboxStarts: true, agents: [{ providerId: 'codex', starts: true }] },
        capacity,
      },
    })
    expect(last(call, 'heartbeat').value).toMatchObject({ sequence: 1, wantedAgents: [] })
    expect(pool.list(projectId)[0]).toMatchObject({
      signedIn: ['claude-code'],
      readiness: { sandbox: { starts: true }, agents: [{ providerId: 'codex', starts: true }] },
      capacity,
    })
    send(call, { case: 'heartbeat', value: { sequence: 3 } })
    expect(ended(call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker heartbeat was out of order.' }])
  })

  it('tells a worker for any project which agents its home wants, as long as it runs nothing', () => {
    const { pool } = home()
    pool.wantAgents(['codex', 'claude-code', 'Not An Agent', 'codex'])
    const call = connect(pool, { anyProject: true, capabilities: [{ projectId: ANY_PROJECT, providerId: 'codex' }] })
    send(call, { case: 'heartbeat', value: { sequence: 1 } })
    expect(last(call, 'heartbeat').value.wantedAgents).toEqual(['codex', 'claude-code'])
  })

  it('asks a worker it set up that runs MCP servers for the programs they start, while it runs nothing, and keeps where it has each', () => {
    const { pool } = home()
    pool.wantServerPrograms(['npx', '-rf', './scripts/mcp.sh', '/usr/local/bin/tool'])
    pool.wantServerPrograms(['uvx', 'npx'])
    pool.wantServerPrograms([])
    expect(pool.serverPrograms(workerId), 'not connected').toBeUndefined()
    const call = connect(pool, {
      runsMcpServers: true,
      reportsSignIn: true,
      readiness: {
        sandboxStarts: true,
        serverPrograms: [
          { name: 'npx', path: '/home/u/.local/share/althar-worker/programs/npx' },
          { name: 'docker', path: '' },
          { name: '-x', path: '' },
          { name: 'uvx', path: 'relative/uvx' },
          { name: 'npx', path: '' },
        ],
      },
    })
    expect(pool.serverPrograms(workerId)).toEqual([
      { name: 'npx', path: '/home/u/.local/share/althar-worker/programs/npx' },
      { name: 'docker' },
    ])
    send(call, {
      case: 'heartbeat',
      value: { sequence: 1, readiness: { sandboxStarts: true, serverPrograms: [{ name: 'uvx', path: '/opt/uv/bin/uvx' }] } },
    })
    expect(last(call, 'heartbeat').value.wantedServerPrograms).toEqual(['uvx', 'npx', '/usr/local/bin/tool'])
    expect(pool.serverPrograms(workerId)).toEqual([{ name: 'uvx', path: '/opt/uv/bin/uvx' }])
  })

  it('gives an older worker no programs to look for, nor one set up by hand, whose programs are its operator’s', () => {
    for (const [hello, programs] of [
      [{ reportsSignIn: true }, null],
      [{ runsMcpServers: true }, undefined],
    ] as const) {
      const { pool } = home()
      pool.wantServerPrograms(['npx'])
      const call = connect(pool, hello)
      send(call, { case: 'heartbeat', value: { sequence: 1 } })
      expect(last(call, 'heartbeat').value.wantedServerPrograms).toEqual([])
      expect(pool.serverPrograms(workerId)).toBe(programs)
    }
  })

  it('tells every worker the workspace’s names at the relay, in order, each once, and only names of the relay’s form', () => {
    const { pool } = home()
    const name = (n: number) => `w-${n.toString(16).padStart(32, '0')}.eu.relay.example`
    const tooLong = `w-${'a'.repeat(32)}.eu.${`${'b'.repeat(60)}.`.repeat(4)}example`
    pool.relayNames([name(1), name(1), 'w-not-a-home.eu.relay.example', tooLong, ...Array.from({ length: 9 }, (_, n) => name(n + 2))])
    // A worker at work on one project hears them too: any stream may be the one that loses the workspace's own addresses.
    const call = connect(pool)
    send(call, { case: 'heartbeat', value: { sequence: 1 } })
    expect(last(call, 'heartbeat').value.relayNames).toEqual(Array.from({ length: 8 }, (_, n) => name(n + 1)))
  })

  it('tells every worker where the workspace may be reached now, each address once and only an address, read again in a while', () => {
    const { pool } = home()
    let addresses = ['192.168.1.2:6770', '192.168.1.2:6770', 'not/an address:1', '[2a02:6b6f:e3be::1]:6770', 'studio.local:6770']
    let reads = 0
    pool.homeAddresses(() => {
      reads += 1
      return addresses
    })
    const call = connect(pool)
    send(call, { case: 'heartbeat', value: { sequence: 1 } })
    expect(last(call, 'heartbeat').value.homeAddresses).toEqual(['192.168.1.2:6770', '[2a02:6b6f:e3be::1]:6770', 'studio.local:6770'])
    // Its networks aren't read each second: the next heartbeat hears what was read.
    addresses = ['10.0.0.9:6770']
    send(call, { case: 'heartbeat', value: { sequence: 2 } })
    expect([last(call, 'heartbeat').value.homeAddresses, reads]).toEqual([
      ['192.168.1.2:6770', '[2a02:6b6f:e3be::1]:6770', 'studio.local:6770'],
      1,
    ])
    // Given anew, they're read anew; where they can't be read, none are said, and a worker keeps those it has.
    pool.homeAddresses(() => {
      throw new Error('no networks')
    })
    send(call, { case: 'heartbeat', value: { sequence: 3 } })
    expect(last(call, 'heartbeat').value.homeAddresses).toEqual([])
  })

  it('ends once its connection goes quiet between heartbeats: a worker of version 1’s, a stream each, sooner', () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      const { pool, connections } = home()
      const call = connect(pool, current)
      vi.advanceTimersByTime(14_000)
      send(call, { case: 'heartbeat', value: { sequence: 1 } })
      vi.advanceTimersByTime(14_000)
      expect(ended(call)).toEqual([])
      vi.advanceTimersByTime(1_000)
      expect(ended(call)).toEqual([{ code: status.UNAVAILABLE, message: 'The worker’s connection went quiet.' }])
      // Gone once no stream of it has come back in the time it has to connect again.
      expect(connections).toEqual([['connected', workerId]])
      vi.advanceTimersByTime(10_000)
      expect(connections).toEqual([
        ['connected', workerId],
        ['disconnected', workerId],
      ])
      // An older worker renews its stream's lease with each heartbeat, for as long as it says it lasts: so does its home.
      const older = connect(home().pool)
      vi.advanceTimersByTime(7_000)
      send(older, { case: 'heartbeat', value: { sequence: 1 } })
      vi.advanceTimersByTime(7_999)
      expect(ended(older)).toEqual([])
      vi.advanceTimersByTime(1)
      expect(ended(older)).toEqual([{ code: status.UNAVAILABLE, message: 'The worker’s connection went quiet.' }])
    } finally {
      vi.useRealTimers()
    }
  })

  it('isn’t said gone where one run’s stream ends and the worker’s next says hello at once', () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      const { pool, connections } = home()
      const run = connect(pool, { sideBySide: true })
      // A run's stream ended by the workspace's refusal, as a request of it that timed out did: the worker opens another at once.
      run.emit('close')
      expect(pool.connected()).toEqual([])
      vi.advanceTimersByTime(1_000)
      const again = connect(pool, { sideBySide: true })
      vi.advanceTimersByTime(7_000)
      send(again, { case: 'heartbeat', value: { sequence: 1 } })
      vi.advanceTimersByTime(7_000)
      expect(ended(again)).toEqual([])
      expect(connections).toEqual([['connected', workerId]])
      // Gone for good, it is said gone, the time it has to connect again after its last stream.
      again.emit('close')
      vi.advanceTimersByTime(9_999)
      expect(connections).toEqual([['connected', workerId]])
      vi.advanceTimersByTime(1)
      expect(connections).toEqual([
        ['connected', workerId],
        ['disconnected', workerId],
      ])
    } finally {
      vi.useRealTimers()
    }
  })

  it('ends as the worker closes it, or sends what isn’t a frame', () => {
    const closing = home()
    const call = connect(closing.pool)
    call.emit('end')
    expect(ended(call)).toEqual([{ code: status.CANCELLED, message: 'The worker closed its agent stream.' }])
    expect(closing.pool.connected()).toEqual([])
    const garbled = home()
    const other = connect(garbled.pool)
    other.emit('data', Buffer.from([0xff, 0xff, 0xff]))
    expect(ended(other)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent an invalid agent frame.' }])
  })

  it('goes on where saying it connected fails', () => {
    const pool = makeAgentWorkerPool(memoryLedger().ledger, () => {
      throw new Error('The listener broke.')
    })
    const call = connect(pool)
    expect(ended(call)).toEqual([])
    call.emit('close')
    expect(pool.connected()).toEqual([])
  })

  it('refuses what is of a run it doesn’t have', () => {
    const { pool } = home()
    const call = connect(pool)
    send(call, { case: 'output', value: { runId: `war_${'2'.repeat(32)}`, data: new Uint8Array([1]) } })
    expect(ended(call)).toEqual([{ code: status.PERMISSION_DENIED, message: 'This stream does not own that agent run.' }])
  })
})

describe('a worker’s copy of each project’s history', () => {
  it('is what its hello said, and how large a send to it may be', () => {
    const { pool } = home()
    expect(pool.history(workerId, projectId)).toBeUndefined()
    connect(pool, { keepsHistory: true, histories: [{ projectId, commits: ['c'.repeat(40)] }] })
    expect(pool.history(workerId, projectId)).toEqual({ keeps: true, commits: ['c'.repeat(40)], maxBytes: 2 ** 32 - 1 })
    expect(pool.history(workerId, otherProject)).toEqual({ keeps: true, commits: [], maxBytes: 2 ** 32 - 1 })
  })

  it('isn’t kept by an older worker, which takes a whole bundle each time', () => {
    const { pool } = home()
    connect(pool, { histories: [{ projectId, commits: ['c'.repeat(40)] }] })
    expect(pool.history(workerId, projectId)).toEqual({ keeps: false, commits: [], maxBytes: 128 * 1024 * 1024 })
  })
})

describe('removing a worker', () => {
  it('tells it the person removed it, and ends each of its streams', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      const { pool, connections } = home()
      const first = connect(pool, { sideBySide: true })
      const second = connect(pool, { sideBySide: true })
      expect(pool.remove(workerId)).toBe(true)
      expect(kinds(first)).toContain('removed')
      // The one told ends once the worker has its words.
      await vi.waitFor(() => expect([first.ended, second.ended]).toEqual([true, true]))
      expect(pool.connected()).toEqual([])
      // Said gone once no stream of it has come back in the time it has to connect again.
      expect(connections.at(-1)).toEqual(['connected', workerId])
      vi.advanceTimersByTime(10_000)
      expect(connections.at(-1)).toEqual(['disconnected', workerId])
    } finally {
      vi.useRealTimers()
    }
  })

  it('does nothing for a worker that isn’t connected', () => {
    expect(home().pool.remove(workerId)).toBe(false)
    expect(home().pool.stopRun(workerId)).toBe(false)
  })
})

describe('whether a worker is ready for an agent', () => {
  const readiness = { sandbox: { starts: true } as const, tools: [], models: [], agents: [{ providerId: 'codex', starts: true }] }

  it('says why a run can’t go there: no check yet, no sandbox, or the agent didn’t start', () => {
    expect(unreadyOf(undefined, 'codex')).toBe('The worker hasn’t checked it can run a task yet.')
    expect(unreadyOf({ ...readiness, sandbox: { starts: false, problem: 'NoBubblewrap' } }, 'codex')).toBe(
      'The worker’s agents’ sandbox can’t start there.',
    )
    // In the agent's own words where its check said them, never sending the person back to where they came from.
    expect(unreadyOf(readiness, 'claude-code')).toBe('The worker hasn’t started this agent once yet.')
    expect(
      unreadyOf({ ...readiness, agents: [{ providerId: 'claude-code', starts: false, problem: 'Not logged in.' }] }, 'claude-code'),
    ).toBe('This agent couldn’t start on the worker: Not logged in.')
    expect(unreadyOf(readiness, 'codex')).toBeUndefined()
  })
})
