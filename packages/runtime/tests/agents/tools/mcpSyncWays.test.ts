import { mkdirSync, readFileSync, statSync, unlinkSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { agentServers, type AgentServers, parseJsonc, type ServerSpec } from '@althar/provider-adapters'
import { describe, expect, it } from 'vitest'

import { fakeAgents, homeWith } from '../../support/agentHome'
import {
  emptyRecord,
  pickWay,
  planSync,
  readRecord,
  reconcile,
  signIn,
  type SyncIo,
  syncState,
  turnOff,
  turnOn,
  undoSince,
} from '../../../src/agents/tools/mcpSync'
import { addServer, removeServer } from '../../../src/coordinator/tools/mcpAdd'

/*
 * How sync writes each kind of server in each agent's own way, what it can't
 * carry to Codex, and the steps around it (a server left apart, a sign-in,
 * Undo of what the person took out), against a temporary home.
 */

const names = (home: string, agent: 'claude' | 'codex' | 'opencode') =>
  agentServers(agent, { homeDir: home })
    .servers.map((server) => server.name)
    .sort()

/** The agents' commands, which refuse what has `words` in it. */
const refusingTo =
  (io: SyncIo, words: string): SyncIo['run'] =>
  async (command, args) =>
    [command, ...args].join(' ').includes(words) ? { code: 1, output: 'no permission to write' } : await io.run(command, args)

const agents = (claude: ReadonlyArray<ServerSpec>, codex: ReadonlyArray<ServerSpec> = []): ReadonlyArray<AgentServers> => [
  { agent: 'claude', file: '~/.claude.json', path: '/nowhere/.claude.json', servers: claude },
  { agent: 'codex', file: '~/.codex/config.toml', path: '/nowhere/config.toml', servers: codex },
  { agent: 'opencode', file: '~/.config/opencode/opencode.json', path: '/nowhere/opencode.json', servers: [] },
]

describe('what sync can’t carry, and what it leaves', () => {
  it('can’t give Codex an SSE server, headers other than a bearer token by its variable, or a command’s environment by name', () => {
    const plan = planSync(
      emptyRecord,
      agents([
        { name: 'events', transport: 'sse', url: 'https://events.example/sse' },
        { name: 'team', transport: 'http', url: 'https://team.example/mcp', headers: { 'X-Team': 'web' } },
        { name: 'plain', transport: 'http', url: 'https://plain.example/mcp', headers: { Authorization: 'Bearer abc' } },
        { name: 'named', transport: 'stdio', command: 'named', env: { HOME_DIR: '${HOME}' } },
        { name: 'fine', transport: 'stdio', command: 'fine', env: { MODE: 'one' } },
      ]),
    )
    const cant = plan.settle.flatMap((each) => (each.kind === 'cant' ? [`${each.server}:${each.agent}:${each.why}`] : []))
    // A token written out is a secret, which goes nowhere.
    expect(cant.sort()).toEqual([
      'events:codex:sse',
      'named:codex:reference',
      'plain:codex:secret',
      'plain:opencode:secret',
      'team:codex:headers',
    ])
    expect(plan.here['events']).toEqual({ claude: 'in', codex: 'cant', opencode: 'missing' })
    expect(plan.adds.filter((each) => each.agent === 'codex').map((each) => each.spec.name)).toEqual(['fine'])
    expect(plan.adds.filter((each) => each.agent === 'opencode').map((each) => each.spec.name)).toEqual(['events', 'fine', 'named', 'team'])
  })

  it('leaves a server set up two ways alone once the person keeps it apart', () => {
    const two = agents([{ name: 'gh', transport: 'stdio', command: 'one' }], [{ name: 'gh', transport: 'stdio', command: 'two' }])
    expect(planSync(emptyRecord, two).settle).toContainEqual(expect.objectContaining({ kind: 'differs', server: 'gh' }))
    const apart = planSync({ ...emptyRecord, picks: { gh: 'apart' } }, two)
    expect(apart.settle).toEqual([])
    expect(apart.adds).toEqual([])
    expect(apart.here['gh']).toEqual({ claude: 'in', codex: 'in', opencode: 'missing' })
  })

  it('leaves a picked way off the agent where the person turned theirs off, or kept it out', () => {
    const plan = planSync({ ...emptyRecord, picks: { gh: 'claude' }, keptOut: { claude: [], codex: [], opencode: ['gh'] } }, [
      { agent: 'claude', file: 'c', path: 'c', servers: [{ name: 'gh', transport: 'stdio', command: 'one' }] },
      { agent: 'codex', file: 'x', path: 'x', servers: [{ name: 'gh', transport: 'stdio', command: 'two', off: true }] },
      { agent: 'opencode', file: 'o', path: 'o', servers: [{ name: 'gh', transport: 'stdio', command: 'three' }] },
    ])
    expect(plan.replaces).toEqual([])
    expect(plan.settle).toEqual([])
  })

  it('waits on a sign-in for a remote server it copied, until the person starts it, in each agent', () => {
    const home = homeWith({})
    const { io } = fakeAgents(home)
    const copied = {
      ...emptyRecord,
      added: [
        { agent: 'codex' as const, spec: { name: 'linear', transport: 'http' as const, url: 'https://mcp.linear.app/mcp' }, at: io.now() },
        {
          agent: 'opencode' as const,
          spec: { name: 'linear', transport: 'http' as const, url: 'https://mcp.linear.app/mcp' },
          at: io.now(),
        },
      ],
    }
    expect(planSync(copied, agents([])).settle).toEqual([{ kind: 'signIn', server: 'linear', agents: ['codex', 'opencode'] }])
    expect(signIn(io, 'codex', 'linear')).toBe('codex mcp login linear')
    expect(signIn(io, 'claude', 'linear')).toBe('claude mcp login linear')
    expect(signIn(io, 'opencode', 'linear')).toBeUndefined()
    const signedIn = readRecord(io).signedIn
    expect(planSync({ ...copied, signedIn }, agents([])).settle).toEqual([])
  })
})

describe('the steps around sync', () => {
  it.skipIf(process.platform === 'win32')('never runs what a server is called as its sign-in is started in a terminal', () => {
    const { io } = fakeAgents(homeWith({}))
    expect(signIn(io, 'claude', 'linear')).toBe('claude mcp login linear')
    expect(signIn(io, 'claude', 'a; touch b')).toBe("claude mcp login 'a; touch b'")
    expect(signIn(io, 'codex', "it's $(touch b)")).toBe("codex mcp login 'it'\\''s $(touch b)'")
  })

  it('only looks while it is off: what each agent has is kept as seen, and nothing is written', async () => {
    const home = homeWith({ claude: { mcpServers: { a: { command: 'a' } } } })
    const { io, calls } = fakeAgents(home)
    const { record, errors } = await reconcile(io)
    expect(errors).toEqual([])
    expect(record.seen.claude).toEqual(['a'])
    expect(record.looked).toBe(true)
    expect(calls).toEqual([])
    expect(names(home, 'codex')).toEqual([])
  })

  it('puts back what the person took out with Undo, once, and does nothing for a line it doesn’t know', async () => {
    const home = homeWith({ claude: { mcpServers: { a: { command: 'a' } } } })
    const { io } = fakeAgents(home)
    await turnOn(io)
    expect(names(home, 'codex')).toEqual(['a'])
    // The person takes a out of Codex by hand.
    writeFileSync(join(home, '.codex', 'config.toml'), 'model = "o3"\n')
    const { record } = await reconcile(io)
    const tookOut = record.since.find((each) => each.kind === 'tookOut')
    expect(tookOut).toMatchObject({ server: 'a', from: 'codex' })
    await undoSince(io, 'no such line')
    await undoSince(io, tookOut!.id)
    expect(names(home, 'codex')).toEqual(['a'])
    expect(readRecord(io).keptOut.codex).toEqual([])
    expect(readRecord(io).since.find((each) => each.id === tookOut!.id)?.undone).toBe(true)
    // A second Undo of the same line does nothing more.
    writeFileSync(join(home, '.codex', 'config.toml'), 'model = "o3"\n')
    await undoSince(io, tookOut!.id)
    expect(names(home, 'codex')).toEqual([])
  })

  it('takes the only server out of OpenCode’s file with the comma after it, which OpenCode couldn’t read there', async () => {
    const home = homeWith({
      claude: { mcpServers: { a: { command: 'a' } } },
      opencode: '{\n  "mcp": {\n    "a": { "type": "local", "command": ["a"], }, // theirs\n  },\n}\n',
    })
    const { io } = fakeAgents(home)
    await removeServer(io, 'a')
    const left = readFileSync(join(home, '.config', 'opencode', 'opencode.json'), 'utf8')
    expect(left).not.toMatch(/\{\s*,/)
    expect(left).toContain('// theirs')
    expect(parseJsonc(left)).toEqual({ mcp: {} })
  })

  it('says why an agent’s command failed in its last line, and goes on with the rest', async () => {
    const home = homeWith({ claude: { mcpServers: { a: { command: 'a' } } } })
    const { io } = fakeAgents(home)
    const failing = { ...io, run: async () => ({ code: 2, output: 'warming up\nno permission to write\n' }) }
    const { errors } = await turnOn(failing)
    expect(errors).toEqual(['Codex: no permission to write'])
    expect(names(home, 'opencode')).toEqual(['a'])
  })

  it('puts the person’s own server back where the one they picked couldn’t be written over it', async () => {
    const mine = { type: 'stdio', command: 'one', timeout: 7 }
    const home = homeWith({
      claude: { mcpServers: { twice: mine } },
      opencode: JSON.stringify({ mcp: { twice: { type: 'local', command: ['two'] } } }),
    })
    const { io } = fakeAgents(home)
    await turnOn(io)
    const refusing = { ...io, run: refusingTo(io, '"two"') }
    const { errors } = await pickWay(refusing, 'twice', 'opencode')
    expect(errors).toEqual(['Claude Code: no permission to write'])
    const claude = JSON.parse(readFileSync(join(home, '.claude.json'), 'utf8')) as { mcpServers: Record<string, unknown> }
    expect(claude.mcpServers).toEqual({ twice: mine })
    expect(readRecord(io).added.map((each) => each.agent)).toEqual(['codex'])
  })

  it('puts back as much of the person’s own as Codex’s command writes, and says where the whole of it is', async () => {
    const home = homeWith({
      claude: { mcpServers: { twice: { command: 'one' } } },
      codex: { mcp_servers: { twice: { command: 'two', startup_timeout_sec: 30 } } },
    })
    const { io } = fakeAgents(home)
    await turnOn(io)
    const refusing = { ...io, run: refusingTo(io, 'codex mcp add twice -- one') }
    const { errors } = await pickWay(refusing, 'twice', 'claude')
    expect(errors).toHaveLength(1)
    const [, copy] = /^Codex: no permission to write Codex: Althar can’t write your own twice back as it was\. .*, (.*)\.$/.exec(
      errors[0]!,
    )!
    expect(readFileSync(copy!, 'utf8')).toContain('startup_timeout_sec = 30')
    expect(agentServers('codex', { homeDir: home }).servers).toEqual([{ name: 'twice', transport: 'stdio', command: 'two', args: [] }])
  })

  it('leaves a server of the person’s where it is in OpenCode’s file as the one they picked is written over it', async () => {
    const own = '{ "mcp": { "twice": { "type": "local", "command": ["two"] }, "z": { "type": "local", "command": ["z"] } } }'
    const home = homeWith({ claude: { mcpServers: { twice: { command: 'one' } } }, opencode: own })
    const { io } = fakeAgents(home)
    await turnOn(io)
    await pickWay(io, 'twice', 'claude')
    const { servers } = agentServers('opencode', { homeDir: home })
    expect(servers.map((server) => [server.name, server.command])).toEqual([
      ['twice', 'one'],
      ['z', 'z'],
    ])
  })

  it('says why an agent’s command failed without the values it was given', async () => {
    const environment = { KEY: 'made-up-for-a-test', NAME: '{env:NAME}' }
    const home = homeWith({ opencode: JSON.stringify({ mcp: { a: { type: 'local', command: ['a', '{'], environment } } }) })
    const { io } = fakeAgents(home)
    const echoing: SyncIo = { ...io, run: async (_, args) => ({ code: 1, output: `no: ${args.join(' ')}` }) }
    const { errors } = await turnOn(echoing)
    expect(errors).toHaveLength(1)
    expect(errors[0]).toMatch(/^Claude Code: no: .*"KEY":"••••","NAME":"\$\{NAME\}"/)
    // Said as a server is added, too.
    const server = { name: 'b', command: 'b', env: { KEY: 'made-up-for-a-test' } }
    await expect(addServer(echoing, server, ['codex'])).rejects.toThrow('KEY=••••')
  })

  it('says a failure that isn’t an error in its own words', async () => {
    const home = homeWith({ claude: { mcpServers: { a: { command: 'a' } } } })
    const { io } = fakeAgents(home)
    const throwing = {
      ...io,
      run: () => {
        throw 'spawn failed'
      },
    }
    const { errors } = await turnOn(throwing)
    expect(errors).toEqual(['spawn failed'])
  })

  it('keeps a pick for a server it hasn’t written yet', async () => {
    const home = homeWith({
      claude: { mcpServers: { gh: { command: 'one' } } },
      codex: { mcp_servers: { gh: { command: 'two' } } },
    })
    const { io } = fakeAgents(home)
    await pickWay(io, 'gh', 'apart')
    expect(readRecord(io).picks).toEqual({ gh: 'apart' })
    expect(names(home, 'opencode')).toEqual([])
  })

  it('takes nothing out where an agent’s file has gone, or is another one, until one that reads says so', async () => {
    const home = homeWith({ claude: { mcpServers: { a: { command: 'a' }, b: { command: 'b' } } } })
    const { io } = fakeAgents(home)
    await turnOn(io)
    const claude = join(home, '.claude.json')
    unlinkSync(claude)
    const { record, errors } = await reconcile(io)
    expect(errors).toEqual([])
    expect(record.keptOut.claude).toEqual([])
    expect(syncState(io).plan.settle).toContainEqual(expect.objectContaining({ kind: 'unreadable', agent: 'claude' }))
    writeFileSync(claude, JSON.stringify({ mcpServers: { a: { command: 'a' } } }))
    expect((await reconcile(io)).record.keptOut.claude).toEqual(['b'])
    // Another of Codex's homes has none of them: the person took nothing out of it.
    const other = { ...io, home: { homeDir: home, env: { CODEX_HOME: join(home, 'other') } } }
    expect((await reconcile(other)).record.keptOut.codex).toEqual([])
    expect((await reconcile(io)).record.added.map((each) => each.agent)).toContain('codex')
  })

  it('gives back what it had taken out as Althar stopped, rather than keep it out', async () => {
    const mine = { type: 'stdio', command: 'one', timeout: 7 }
    const home = homeWith({
      claude: { mcpServers: { twice: mine } },
      opencode: JSON.stringify({ mcp: { twice: { type: 'local', command: ['two'] } } }),
    })
    const { io } = fakeAgents(home)
    await turnOn(io)
    const claude = () =>
      (JSON.parse(readFileSync(join(home, '.claude.json'), 'utf8')) as { mcpServers: Record<string, unknown> }).mcpServers
    // Althar goes with the old one out and the new one not in: its command never comes back.
    let stopped = () => {}
    const stops = new Promise<void>((resolve) => (stopped = resolve))
    const stopping: SyncIo = {
      ...io,
      run: (command, args) => {
        if (args[1] !== 'add-json') return io.run(command, args)
        stopped()
        return new Promise(() => {})
      },
    }
    void pickWay(stopping, 'twice', 'opencode')
    await stops
    expect(claude()).toEqual({})
    // Started again, over the same folder.
    const refusing = { ...io, folder: `${io.folder}/.`, run: refusingTo(io, '"two"') }
    const { record } = await reconcile(refusing)
    expect(claude()).toEqual({ twice: mine })
    expect(record.keptOut.claude).toEqual([])
  })

  it('gives back, as the switch goes off, the person’s own that a pick was written over', async () => {
    const mine = { type: 'stdio', command: 'one', timeout: 7 }
    const own = '{ "mcp": { "twice": { "type": "local", "command": ["two"] } } }'
    const home = homeWith({ claude: { mcpServers: { twice: mine } }, opencode: own })
    const { io } = fakeAgents(home)
    await turnOn(io)
    await pickWay(io, 'twice', 'opencode')
    expect(readFileSync(join(home, '.claude.json'), 'utf8')).toContain('two')
    expect(await turnOff(io, true)).toEqual({ errors: [] })
    const claude = JSON.parse(readFileSync(join(home, '.claude.json'), 'utf8')) as { mcpServers: Record<string, unknown> }
    expect(claude.mcpServers).toEqual({ twice: mine })
    expect(readFileSync(join(home, '.config', 'opencode', 'opencode.json'), 'utf8')).toBe(own)
  })

  it('writes over no record it can’t read, and says so', async () => {
    const home = homeWith({ claude: { mcpServers: { a: { command: 'a' } } } })
    const { io, calls } = fakeAgents(home)
    mkdirSync(io.folder, { recursive: true })
    const kept = join(io.folder, 'mcp-sync.json')
    writeFileSync(kept, '{"on": tr')
    await expect(turnOn(io)).rejects.toThrow('Althar can’t read what it keeps in')
    expect(readFileSync(kept, 'utf8')).toBe('{"on": tr')
    expect(calls).toEqual([])
    expect(syncState(io).record.errors).toHaveLength(1)
  })

  it.skipIf(process.platform === 'win32')('makes a file of an agent’s, and each copy, the person’s alone to read', async () => {
    const home = homeWith({ claude: { mcpServers: { a: { command: 'a' } } } })
    const { io } = fakeAgents(home)
    const { record } = await turnOn(io)
    const mode = (path: string) => statSync(path).mode & 0o777
    expect(mode(join(home, '.config', 'opencode', 'opencode.json'))).toBe(0o600)
    await pickWay(io, 'a', 'apart')
    expect(Object.values(record.backups).map(mode)).toEqual(Object.values(record.backups).map(() => 0o600))
  })
})
