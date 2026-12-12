import { createHash } from 'node:crypto'
import { PassThrough } from 'node:stream'
import { setImmediate as nextTurn } from 'node:timers/promises'

import { create } from '@bufbuild/protobuf'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { makeManagedCommands, OLDER_WORKER_COMMANDS, type ManagedPayload } from '../../src/agentRuns/agentManaged.ts'
import { makeKeptHelper, type KeptHelper } from '../../src/agentRuns/agentKept.ts'
import type { WorkerCheckout } from '../../src/agentRuns/agentCheckout.ts'
import {
  AgentManagedExitSchema,
  AgentManagedOutputSchema,
  AgentManagedRefSchema,
  AgentRunOutcome,
  AgentTerminalFrontSchema,
  type AgentHomeFrame,
} from '../../src/index.ts'

/*
 * What a run's worker runs in its folder beside the agent: the project's commands, helpers of another agent, and the
 * person's terminals. What the home asks the worker to start, send and stop, what it takes back, and what ends the
 * stream where the worker answers wrongly.
 */

const runId = `war_${'1'.repeat(32)}`
const id = `proc_${'7'.repeat(32)}`
const other = `proc_${'8'.repeat(32)}`
const directory = 'app'
type Sent = NonNullable<AgentHomeFrame['payload']>

const commands = ({
  available = true,
  owns = (): boolean => true,
  unfit = (): 'agent' | 'update' | undefined => undefined,
  previews = undefined as Parameters<typeof makeManagedCommands>[6],
  limit = undefined as number | undefined,
  release = undefined as Parameters<typeof makeManagedCommands>[8],
  busy = undefined as ((error: unknown) => boolean) | undefined,
  keep = undefined as Map<string, KeptHelper> | undefined,
  sending = async (): Promise<void> => undefined,
} = {}) => {
  const sent: Sent[] = []
  const refused: string[] = []
  const managed = makeManagedCommands(
    runId,
    available,
    owns,
    async (payload) => {
      sent.push(payload!)
      await sending()
    },
    (message) => void refused.push(message),
    unfit,
    previews,
    limit,
    release,
    busy,
    keep,
  )
  return { managed, sent, refused, kinds: () => sent.map((one) => one.case) }
}

const ref = (commandId = id) => create(AgentManagedRefSchema, { runId, commandId })
const ready = (commandId = id): ManagedPayload => ({ case: 'managedReady', value: ref(commandId) })
const output = (data: Uint8Array, commandId = id): ManagedPayload => ({
  case: 'managedOutput',
  value: create(AgentManagedOutputSchema, { managed: ref(commandId), data }),
})
const exit = (value: { outcome: AgentRunOutcome; exitCode?: number }, commandId = id): ManagedPayload => ({
  case: 'managedExit',
  value: create(AgentManagedExitSchema, { managed: ref(commandId), ...value }),
})
const front = (name: string, commandId = id): ManagedPayload => ({
  case: 'terminalFront',
  value: create(AgentTerminalFrontSchema, { managed: ref(commandId), name }),
})
const exited = { outcome: AgentRunOutcome.EXITED, exitCode: 0 }

afterEach(() => void vi.useRealTimers())

describe('a project’s command on a worker', () => {
  it('starts in its folder, gives its output as it comes, and ends as the worker says', async () => {
    const { managed, sent } = commands()
    const printed: string[] = []
    const starting = managed.start({
      id,
      directory,
      command: 'bun dev',
      output: (bytes) => void printed.push(Buffer.from(bytes).toString()),
    })
    expect(sent).toEqual([{ case: 'managedStart', value: expect.objectContaining({ managed: ref(), directory, command: 'bun dev' }) }])
    managed.receive(ready())
    const process = await starting
    expect(process.ownsProcess?.()).toBe(true)
    expect(process.write).toBeUndefined()
    managed.receive(output(Buffer.from('listening')))
    expect(printed).toEqual(['listening'])
    managed.receive(exit(exited))
    await expect(process.exit).resolves.toMatchObject({ outcome: AgentRunOutcome.EXITED, exitCode: 0 })
    expect(process.ownsProcess?.()).toBe(false)
  })

  it('is stopped once, and says where the worker couldn’t confirm it stopped', async () => {
    const { managed, sent } = commands()
    const starting = managed.start({ id, directory, command: 'bun dev', output: () => undefined })
    managed.receive(ready())
    const process = await starting
    const stopping = [process.stop(), process.stop()]
    expect(sent.filter((one) => one.case === 'managedStop')).toHaveLength(1)
    managed.receive(exit({ outcome: AgentRunOutcome.UNCONFIRMED }))
    for (const one of stopping) await expect(one).rejects.toThrow('The worker could not confirm that the command stopped.')
    const again = managed.start({ id, directory, command: 'bun dev', output: () => undefined })
    managed.receive(ready())
    const stopped = (await again).stop()
    managed.receive(exit({ outcome: AgentRunOutcome.STOPPED }))
    await stopped
  })

  it('fails to start where the worker couldn’t start it', async () => {
    const { managed } = commands()
    const starting = managed.start({ id, directory, command: 'nope', output: () => undefined })
    managed.receive(exit({ outcome: AgentRunOutcome.START_FAILED }))
    await expect(starting).rejects.toThrow('The worker could not start this command. Check its project folder and worker log.')
  })

  it('isn’t started where it can’t be, in words that say why', async () => {
    const output = () => undefined
    await expect(commands({ owns: () => false }).managed.start({ id, directory, command: 'x', output })).rejects.toThrow(
      'The worker no longer owns this checkout.',
    )
    await expect(commands({ available: false }).managed.start({ id, directory, command: 'x', output })).rejects.toThrow(
      'Update this worker to start project commands.',
    )
    const invalid = 'This command is too large or has an invalid workspace folder.'
    for (const given of [
      { id: 'proc_1', directory, command: 'x' },
      { id, directory: 'a'.repeat(1_025), command: 'x' },
      { id, directory, command: 'x'.repeat(2_049) },
      { id, directory, command: '  ' },
      { id, directory, command: 'a\0b' },
    ])
      await expect(commands().managed.start({ ...given, output })).rejects.toThrow(invalid)
    const { managed } = commands()
    void managed.start({ id, directory, command: 'x', output })
    await expect(managed.start({ id, directory, command: 'x', output })).rejects.toThrow('This command is already running on the worker.')
  })

  it('runs no more at once than an older worker takes', async () => {
    const { managed } = commands()
    for (let at = 0; at < OLDER_WORKER_COMMANDS; at++)
      void managed.start({ id: `proc_${String(at).repeat(32)}`, directory, command: 'x', output: () => undefined })
    await expect(managed.start({ id: `proc_${'a'.repeat(32)}`, directory, command: 'x', output: () => undefined })).rejects.toThrow(
      `Update this worker to run more than ${OLDER_WORKER_COMMANDS} of a task’s commands, helpers and terminals at once`,
    )
    const newer = commands({ release: {} })
    for (let at = 0; at <= OLDER_WORKER_COMMANDS; at++)
      void newer.managed.start({ id: `proc_${at.toString(16).repeat(32)}`, directory, command: 'x', output: () => undefined })
    expect(newer.sent).toHaveLength(OLDER_WORKER_COMMANDS + 1)
  })

  it('opens a preview of a port it serves, while it runs', async () => {
    const opened: Array<[string, number]> = []
    const tunnel = new PassThrough()
    let alive: () => boolean = () => false
    const previews = {
      open: async (commandId: string, port: number, active: () => boolean) => {
        opened.push([commandId, port])
        alive = active
        return tunnel
      },
      close: vi.fn(),
    }
    const { managed } = commands({ previews })
    const starting = managed.start({ id, directory, command: 'bun dev', output: () => undefined })
    managed.receive(ready())
    const process = await starting
    await expect(process.preview!(3000)).resolves.toBe(tunnel)
    expect(opened).toEqual([[id, 3000]])
    expect(alive()).toBe(true)
    for (const port of [0, 65_536, 1.5]) await expect(process.preview!(port)).rejects.toThrow('Choose a valid worker preview port.')
    managed.receive(exit(exited))
    expect(alive()).toBe(false)
    expect(previews.close).toHaveBeenCalledWith(id)
  })

  it('ends the stream where the worker doesn’t confirm it in ten seconds, or can’t be sent it', async () => {
    vi.useFakeTimers()
    const { managed, refused } = commands()
    void managed.start({ id, directory, command: 'x', output: () => undefined })
    vi.advanceTimersByTime(10_000)
    expect(refused).toEqual(['The worker did not confirm the managed command in time.'])
    vi.useRealTimers()
    const failing = commands({ sending: () => Promise.reject(new Error('closed')) })
    void failing.managed.start({ id, directory, command: 'x', output: () => undefined })
    await nextTurn()
    expect(failing.refused).toEqual(['Could not send a command frame to the worker.'])
  })
})

describe('what the worker says of its commands', () => {
  it('ends the stream where it isn’t of a command started here, or comes out of turn', async () => {
    const refusedFor = async (frames: ReadonlyArray<ManagedPayload>) => {
      const { managed, refused } = commands()
      void managed.start({ id, directory, command: 'x', output: () => undefined }).catch(() => undefined)
      for (const frame of frames) managed.receive(frame)
      return refused
    }
    const unassigned = 'The worker sent an unassigned managed command.'
    expect(await refusedFor([ready(other)])).toEqual([unassigned])
    expect(
      await refusedFor([{ case: 'managedReady', value: create(AgentManagedRefSchema, { runId: `war_${'2'.repeat(32)}`, commandId: id }) }]),
    ).toEqual([unassigned])
    expect(await refusedFor([{ case: 'managedOutput', value: create(AgentManagedOutputSchema, { data: new Uint8Array(1) }) }])).toEqual([
      unassigned,
    ])
    // What ran in front of a terminal that has closed since is no one's now: let go.
    expect(await refusedFor([front('vim', other)])).toEqual([])
    expect(await refusedFor([ready(), ready()])).toEqual(['The worker sent unexpected command readiness.'])
    const output = 'The worker sent invalid command output.'
    expect(await refusedFor([output_(new Uint8Array(1))])).toEqual([output])
    expect(await refusedFor([ready(), output_(new Uint8Array())])).toEqual([output])
    expect(await refusedFor([ready(), output_(new Uint8Array(2_049))])).toEqual([output])
    const result = 'The worker sent an invalid command result.'
    expect(await refusedFor([exit(exited)])).toEqual([result])
    expect(await refusedFor([ready(), exit({ outcome: AgentRunOutcome.EXITED })])).toEqual([result])
    expect(await refusedFor([ready(), exit({ outcome: AgentRunOutcome.EXITED, exitCode: 256 })])).toEqual([result])
    expect(await refusedFor([ready(), exit({ outcome: AgentRunOutcome.STOPPED, exitCode: 1 })])).toEqual([result])
    expect(await refusedFor([ready(), exit({ outcome: AgentRunOutcome.UNSPECIFIED })])).toEqual([result])
    expect(await refusedFor([ready(), front('vim')])).toEqual(['The worker sent what runs in a terminal that isn’t one.'])
  })

  it('fails what is under way as the stream closes', async () => {
    const { managed } = commands()
    const starting = managed.start({ id, directory, command: 'x', output: () => undefined })
    const running = managed.start({ id: other, directory, command: 'x', output: () => undefined })
    managed.receive(ready(other))
    const process = await running
    managed.close(new Error('The worker disconnected.'))
    await expect(starting).rejects.toThrow('The worker disconnected.')
    await expect(process.exit).rejects.toThrow('The worker disconnected.')
    expect(process.ownsProcess?.()).toBe(false)
  })
})

const output_ = (data: Uint8Array, commandId = id) => output(data, commandId)

describe('a helper on a worker', () => {
  const providerId = 'codex'
  const checkoutOf = (bytes: ReadonlyArray<Uint8Array>, size = bytes.reduce((sum, one) => sum + one.byteLength, 0)): WorkerCheckout => ({
    size,
    sha256: createHash('sha256').update(Buffer.concat(bytes)).digest(),
    head: 'a'.repeat(40),
    contents: async function* () {
      yield* bytes
    },
  })

  it('starts as the agent the worker has, and is sent what the lead writes, in frames', async () => {
    const { managed, sent, kinds } = commands()
    const starting = managed.start({ id, directory, providerId, output: () => undefined })
    expect(sent[0]).toEqual({ case: 'helperStart', value: expect.objectContaining({ managed: ref(), directory, providerId }) })
    managed.receive(ready())
    const helper = await starting
    await helper.write!(new Uint8Array(3_000))
    expect(kinds()).toEqual(['helperStart', 'helperInput', 'helperInput'])
    expect(helper.preview).toBeUndefined()
    managed.receive(exit(exited))
    await expect(helper.write!(new Uint8Array(1))).rejects.toThrow('The worker helper has stopped.')
  })

  it('isn’t started where the worker hasn’t its agent, or is too old for it', async () => {
    await expect(commands({ unfit: () => 'agent' }).managed.start({ id, directory, providerId, output: () => undefined })).rejects.toThrow(
      'This worker doesn’t have the helper’s agent for this project.',
    )
    await expect(commands({ unfit: () => 'update' }).managed.start({ id, directory, providerId, output: () => undefined })).rejects.toThrow(
      'Update this worker to start this helper on it.',
    )
  })

  it('takes its checkout and skills with it, in frames, and has longer to start', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const { managed, kinds, sent, refused } = commands()
    const checkout = checkoutOf([new Uint8Array(3_000), new Uint8Array(10)])
    const starting = managed.start({
      id,
      directory,
      providerId,
      checkout,
      skills: [{ path: 'skill/SKILL.md', data: Buffer.from('# Skill'), executable: false }],
      output: () => undefined,
    })
    await nextTurn()
    expect(kinds()).toEqual(['helperStart', 'helperCheckoutChunk', 'helperCheckoutChunk', 'helperCheckoutChunk', 'helperSkillsChunk'])
    expect(sent[0]).toMatchObject({ value: { checkout: { size: 3_010, head: 'a'.repeat(40) }, skills: { size: expect.any(Number) } } })
    vi.advanceTimersByTime(10_000)
    expect(refused).toEqual([])
    managed.receive(ready())
    const helper = await starting
    expect(managed.ownsCheckout(id)).toBe(true)
    expect(managed.ownsCheckout(other)).toBe(false)
    await helper.write!(new Uint8Array(1))
    expect(kinds().at(-1)).toBe('helperInput')
  })

  it('has as long to start as its worker gives a fetch from the code host, where its copy comes from there', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const { managed, refused } = commands()
    // Nothing sent: the copy is the host's commit, which the worker fetches with its hour for it.
    const fetched: WorkerCheckout = {
      ...checkoutOf([]),
      size: 0,
      remote: { url: 'https://github.com/meridian/api.git', have: ['a'.repeat(40)] },
    }
    const starting = managed.start({ id, directory, providerId, checkout: fetched, output: () => undefined })
    await nextTurn()
    // Far past the three minutes a send alone has: the worker is still within its hour for the fetch.
    vi.advanceTimersByTime(45 * 60_000)
    expect(refused).toEqual([])
    managed.receive(ready())
    await expect(starting).resolves.toBeDefined()
  })

  it('stops waiting for a helper whose copy it sent once the time a send has is past', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const { managed, refused } = commands()
    void managed
      .start({ id, directory, providerId, checkout: checkoutOf([new Uint8Array(10)]), output: () => undefined })
      .catch(() => undefined)
    await nextTurn()
    vi.advanceTimersByTime(4 * 60_000)
    expect(refused).toEqual(['The worker did not confirm the managed command in time.'])
  })

  it('ends the stream where its checkout isn’t the size it said, and is refused where it is too large', async () => {
    const shorter = commands()
    void shorter.managed.start({ id, directory, providerId, checkout: checkoutOf([new Uint8Array(1)], 2), output: () => undefined })
    await nextTurn()
    expect(shorter.refused).toEqual(['Could not send the checkout or selected skills to the worker helper.'])
    const longer = commands()
    void longer.managed.start({ id, directory, providerId, checkout: checkoutOf([new Uint8Array(3)], 2), output: () => undefined })
    await nextTurn()
    expect(longer.refused).toEqual(['Could not send the checkout or selected skills to the worker helper.'])
    await expect(
      commands({ limit: 2 }).managed.start({
        id,
        directory,
        providerId,
        checkout: checkoutOf([new Uint8Array(3)]),
        output: () => undefined,
      }),
    ).rejects.toThrow('The helper’s checkout is too large or incomplete.')
  })

  it('stops sending its checkout once it is stopped, and isn’t sent one where the run has moved on', async () => {
    let more: () => void = () => undefined
    const { managed, kinds, refused } = commands()
    const checkout: WorkerCheckout = {
      ...checkoutOf([new Uint8Array(2)]),
      contents: async function* () {
        yield new Uint8Array(1)
        await new Promise<void>((resolve) => (more = resolve))
        yield new Uint8Array(1)
      },
    }
    const starting = managed.start({ id, directory, providerId, checkout, output: () => undefined })
    void starting.catch(() => undefined)
    await nextTurn()
    expect(kinds()).toEqual(['helperStart', 'helperCheckoutChunk'])
    managed.close(new Error('The worker disconnected.'))
    more()
    await expect(starting).rejects.toThrow('The worker disconnected.')
    await nextTurn()
    expect(kinds()).toEqual(['helperStart', 'helperCheckoutChunk'])
    expect(refused).toEqual([])
    let owns = true
    const moved = commands({ owns: () => owns })
    void moved.managed
      .start({ id, directory, providerId, checkout: checkoutOf([new Uint8Array(1)]), output: () => undefined })
      .catch(() => undefined)
    owns = false
    await nextTurn()
    expect(moved.kinds()).toEqual([])
  })

  it('is kept through a dropped stream, and taken up again on the next', async () => {
    const keep = new Map<string, KeptHelper>()
    const first = commands({ keep })
    const said: string[] = []
    const starting = first.managed.start({ id, directory, providerId, output: (bytes) => void said.push(Buffer.from(bytes).toString()) })
    first.managed.receive(ready())
    const helper = await starting
    expect(keep.has(id)).toBe(true)
    first.managed.receive(output(Buffer.from('thinking')))
    expect(said).toEqual(['thinking'])
    first.managed.detach(new Error('The worker disconnected.'))
    expect(helper.ownsProcess?.()).toBe(true)
    const second = commands({ keep })
    expect(second.managed.adopt(keep.get(id)!, 0)).toBe(true)
    second.managed.receive(output(Buffer.from('done')))
    expect(said).toEqual(['thinking', 'done'])
    await helper.write!(Buffer.from('next'))
    await nextTurn()
    expect(second.kinds()).toEqual(['helperInput'])
    second.managed.receive(exit(exited))
    await expect(helper.exit).resolves.toMatchObject({ outcome: AgentRunOutcome.EXITED })
    expect(keep.has(id)).toBe(false)
  })

  it('is lost where the next stream hasn’t what it was sent, and where it was still starting as the stream dropped', async () => {
    const keep = new Map<string, KeptHelper>()
    const kept = makeKeptHelper(id, false, () => undefined)
    keep.set(id, kept)
    const { managed, kinds } = commands({ keep })
    // The worker says it took more than it was ever sent.
    expect(managed.adopt(kept, 10)).toBe(false)
    expect(keep.has(id)).toBe(false)
    expect(kinds()).toEqual(['managedStop'])
    await expect(kept.exit).rejects.toThrow('The worker came back without this agent')
    const starting = commands({ keep })
    const helper = starting.managed.start({ id: other, directory, providerId, output: () => undefined })
    starting.managed.detach(new Error('The worker disconnected.'))
    await expect(helper).rejects.toThrow('The worker disconnected.')
  })
})

describe('a terminal on a worker', () => {
  const opened = async (given: Parameters<typeof commands>[0] = {}) => {
    const terminals = commands({ release: { terminals: true }, ...given })
    const fronts: string[] = []
    const printed: string[] = []
    const opening = terminals.managed.terminal({
      id,
      directory,
      cols: 80.7,
      rows: Number.NaN,
      output: (bytes) => void printed.push(Buffer.from(bytes).toString()),
      front: (name) => void fronts.push(name),
    })
    terminals.managed.receive(ready())
    return { ...terminals, terminal: await opening, fronts, printed }
  }

  it('opens the person’s shell at a size, shows what it prints and what runs in front of it, and takes what is typed', async () => {
    const { managed, sent, terminal, fronts, printed, kinds } = await opened()
    expect(sent[0]).toEqual({ case: 'terminalStart', value: expect.objectContaining({ directory, cols: 80, rows: 1 }) })
    managed.receive(output(Buffer.from('$ ')))
    managed.receive(front('vim'))
    expect([printed, fronts]).toEqual([['$ '], ['vim']])
    await terminal.write(new Uint8Array(2_049))
    terminal.resize(10_000, 24)
    terminal.hold(true)
    expect(kinds()).toEqual(['terminalStart', 'helperInput', 'helperInput', 'terminalSize', 'terminalFlow'])
    expect(sent.at(-2)).toMatchObject({ value: { cols: 4_096, rows: 24 } })
    expect(sent.at(-1)).toMatchObject({ value: { paused: true } })
  })

  it('closes once, says where the worker couldn’t confirm it, and takes nothing after', async () => {
    const { managed, terminal, kinds } = await opened()
    const closing = [terminal.stop(), terminal.stop()]
    managed.receive(exit({ outcome: AgentRunOutcome.UNCONFIRMED }))
    for (const one of closing) await expect(one).rejects.toThrow('The worker could not confirm that the terminal closed.')
    await expect(terminal.write(new Uint8Array(1))).rejects.toThrow('The terminal has closed.')
    terminal.resize(1, 1)
    terminal.hold(false)
    expect(kinds()).toEqual(['terminalStart', 'managedStop'])
    const again = await opened()
    const closed = again.terminal.stop()
    again.managed.receive(exit({ outcome: AgentRunOutcome.STOPPED }))
    await closed
  })

  it('isn’t opened where the worker is too old, the run has moved on, or the folder is wrong', async () => {
    const request = { id, directory, cols: 80, rows: 24, output: () => undefined, front: () => undefined }
    await expect(commands().managed.terminal(request)).rejects.toThrow('Update this worker to open terminals in its task folders.')
    await expect(commands({ owns: () => false, release: { terminals: true } }).managed.terminal(request)).rejects.toThrow(
      'The worker no longer owns this checkout.',
    )
    await expect(commands({ release: { terminals: true } }).managed.terminal({ ...request, directory: 'a'.repeat(1_025) })).rejects.toThrow(
      'This terminal has an invalid workspace folder.',
    )
    const { managed } = commands({ release: { terminals: true, most: 1 } })
    void managed.terminal(request).catch(() => undefined)
    await expect(managed.terminal({ ...request, id: other })).rejects.toThrow('its release runs at most 1.')
  })

  it('ends the stream where the worker names what runs in front of it wrongly, or before it opened', async () => {
    const { managed, refused } = await opened()
    managed.receive(front('a\u0007b'))
    managed.receive(front(''))
    expect(refused).toEqual(Array(2).fill('The worker sent what runs in a terminal that isn’t one.'))
    const starting = commands({ release: { terminals: true } })
    void starting.managed
      .terminal({ id, directory, cols: 80, rows: 24, output: () => undefined, front: () => undefined })
      .catch(() => undefined)
    starting.managed.receive(front('vim'))
    expect(starting.refused).toEqual(['The worker sent what runs in a terminal that isn’t one.'])
  })

  it('ends the stream where the worker doesn’t confirm its stop in ten seconds', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const { terminal, refused } = await opened()
    void terminal.stop().catch(() => undefined)
    vi.advanceTimersByTime(10_000)
    expect(refused).toEqual(['The worker did not confirm the managed command in time.'])
  })
})
