import { mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { checkHealth, emptyHealth, type HealthRecord, noteServerStatus, readHealth } from '../../../src/agents/tools/mcpHealth'
import type { Run, SyncIo } from '../../../src/agents/tools/mcpSync'

/*
 * How the person's servers stand in each of their agents, read from each agent's own list command (its keeper reads
 * what each prints: provider-adapters' serverLists.test.ts): the check that asks them, with a fake of each command,
 * keeping what they said in a folder of the test's own.
 */

const CLAUDE = [
  'Checking MCP server health…',
  '',
  'linear: https://mcp.linear.app/mcp (HTTP) - ⚠ Needs authentication',
  'playwright: npx @playwright/mcp@latest - ✓ Connected',
  'notion: https://mcp.notion.com/mcp (HTTP) - ✗ Failed to connect',
  'bogus: definitely-not-a-command x - y - ✘ Failed to connect — ENOENT: Executable not found in $PATH: "definitely-not-a-command"',
  'remote: https://example.com/mcp (HTTP) - ✘ Failed to connect — HTTP 502: Streamable HTTP error: Error POSTing to endpoint:',
  '      upstream went away',
  'plugin:github:github: https://api.githubcopilot.com/mcp (HTTP) - ✓ Connected',
  'claude.ai Gmail: https://gmail.mcp.claude.com/mcp - ⏸ Pending approval',
  'odd: something - ⁇ Beyond words',
  'not a server line at all',
].join('\n')

const CODEX_JSON = JSON.stringify([
  { name: 'bogus', enabled: true, transport: { type: 'stdio', command: 'x', args: ['a - b'] }, auth_status: 'unsupported' },
  {
    name: 'linear',
    enabled: true,
    transport: { type: 'streamable_http', url: 'https://mcp.linear.app/mcp' },
    auth_status: 'not_logged_in',
  },
  { name: 'tok', enabled: true, transport: { type: 'streamable_http', url: 'https://a' }, auth_status: 'bearer_token' },
  { name: 'oauth', enabled: true, transport: { type: 'streamable_http', url: 'https://b' }, auth_status: 'o_auth' },
  { name: 'later', enabled: true, transport: { type: 'streamable_http', url: 'https://c' }, auth_status: 'something_new' },
  { name: 'bare', enabled: true },
  { enabled: true },
  'odd',
])

type Answer = { readonly code: number; readonly output: string } | 'throws' | (() => Promise<{ code: number; output: string }>)

/** A fake of each agent's own command: what each answers, and each call kept. */
const agents = (answers: Readonly<Record<string, Answer>>, folder = join(mkdtempSync(join(tmpdir(), 'althar-health-')), 'profile')) => {
  const calls: Array<string> = []
  let clock = Date.parse('2026-11-08T10:00:00.000Z')
  const run: Run = async (command, args) => {
    const line = [command, ...args].join(' ')
    calls.push(line)
    const answer = answers[line] ?? answers[command] ?? { code: 127, output: `Its \`${command}\` command isn’t on this computer.` }
    if (answer === 'throws') throw new Error('it broke')
    return typeof answer === 'function' ? answer() : answer
  }
  const io: SyncIo = { home: { homeDir: folder, env: {} }, folder, run, now: () => new Date(clock).toISOString() }
  return { io, calls, later: (millis: number) => (clock += millis) }
}

const HOUR = 60 * 60 * 1000

describe('asking the agents how their servers stand', () => {
  it('asks each agent at once and keeps what each said, by server and agent', async () => {
    const { io, calls } = agents({
      claude: { code: 0, output: CLAUDE },
      'codex mcp list --json': { code: 0, output: CODEX_JSON },
      opencode: { code: 0, output: '✗ notion  failed: Connection closed' },
    })
    const record = await checkHealth(io)
    expect(calls.sort()).toEqual(['claude mcp list', 'codex mcp list --json', 'opencode mcp list'])
    expect(record.checkedAt).toBe('2026-11-08T10:00:00.000Z')
    expect(record.servers['linear']).toEqual({
      claude: { status: 'needs-auth', at: '2026-11-08T10:00:00.000Z' },
      codex: { status: 'needs-auth', at: '2026-11-08T10:00:00.000Z' },
    })
    expect(record.servers['notion']?.opencode).toEqual({ status: 'failed', why: 'Connection closed', at: '2026-11-08T10:00:00.000Z' })
    expect(readHealth(io)).toEqual(record)
    // Written whole, with nothing left beside it.
    expect(readdirSync(io.folder)).toEqual(['mcp-health.json'])
  })

  it('asks none twice at once: a second check while one runs gets the first one’s answer', async () => {
    let release: (() => void) | undefined
    const held = new Promise<void>((resolve) => (release = resolve))
    const { io, calls } = agents({
      claude: async () => {
        await held
        return { code: 0, output: 'a: b - ✓ Connected' }
      },
    })
    const one = checkHealth(io)
    const two = checkHealth(io)
    release!()
    const [first, second] = await Promise.all([one, two])
    expect(second).toBe(first)
    expect(calls.filter((call) => call.startsWith('claude'))).toHaveLength(1)
    // Once it is done, the next check asks again.
    await checkHealth(io)
    expect(calls.filter((call) => call.startsWith('claude'))).toHaveLength(2)
  })

  it('keeps what an agent that couldn’t be asked said last, for a day', async () => {
    const answers: Record<string, Answer> = {
      claude: { code: 0, output: 'a: b - ✓ Connected\nc: d - ✗ Failed to connect — boom' },
      opencode: { code: 0, output: '✓ a  connected' },
    }
    const { io, later } = agents(answers)
    await checkHealth(io)
    later(HOUR)
    // Claude Code fails now, and OpenCode no longer lists `a`.
    answers['claude'] = { code: 1, output: 'Error: something' }
    answers['opencode'] = { code: 0, output: 'No MCP servers configured' }
    const next = await checkHealth(io)
    expect(next.servers).toEqual({
      a: { claude: { status: 'connected', at: '2026-11-08T10:00:00.000Z' } },
      c: { claude: { status: 'failed', why: 'boom', at: '2026-11-08T10:00:00.000Z' } },
    })
    expect(next.checkedAt).toBe('2026-11-08T11:00:00.000Z')
    later(24 * HOUR)
    expect((await checkHealth(io)).servers).toEqual({})
  })

  it('asks none that isn’t on this computer, nor one that times out, fails or throws, and says no reason for it', async () => {
    const { io } = agents({
      // As `runIn` gives back a command killed at its 60 seconds: not 0, with what it said so far.
      claude: { code: 1, output: 'Checking MCP server health…\n\nlinear: https://a (HTTP) - ✓ Connec' },
      'codex mcp list --json': 'throws',
    })
    expect(await checkHealth(io)).toEqual({ checkedAt: '2026-11-08T10:00:00.000Z', servers: {} })
  })

  it('falls back to the table where Codex refuses --json, and to nothing where it fails otherwise', async () => {
    const refused = agents({
      'codex mcp list --json': { code: 2, output: "error: unexpected argument '--json' found" },
      'codex mcp list': { code: 0, output: 'Name    Url        Status   Auth\nlinear  https://a  enabled  Not logged in' },
    })
    expect((await checkHealth(refused.io)).servers).toEqual({ linear: { codex: { status: 'needs-auth', at: '2026-11-08T10:00:00.000Z' } } })
    const broken = agents({ 'codex mcp list --json': { code: 1, output: 'Error: config.toml has a mistake' } })
    await checkHealth(broken.io)
    expect(broken.calls).not.toContain('codex mcp list')
    // An older Codex whose table fails too says nothing.
    const failed = agents({
      'codex mcp list --json': { code: 2, output: "error: unexpected argument '--json' found" },
      'codex mcp list': { code: 1, output: 'error: config.toml has a mistake' },
    })
    expect((await checkHealth(failed.io)).servers).toEqual({})
    expect(failed.calls).toContain('codex mcp list')
  })

  it('reads a damaged record as empty, and checks over it', async () => {
    const { io } = agents({ opencode: { code: 0, output: '✓ a  connected' } })
    mkdirSync(io.folder, { recursive: true })
    writeFileSync(join(io.folder, 'mcp-health.json'), '{"checkedAt": "2026-11-0')
    expect(readHealth(io)).toEqual(emptyHealth)
    writeFileSync(
      join(io.folder, 'mcp-health.json'),
      JSON.stringify({ checkedAt: 4, servers: { a: { claude: { status: 'odd' } }, b: 'x' } }),
    )
    expect(readHealth(io)).toEqual(emptyHealth)
    writeFileSync(join(io.folder, 'mcp-health.json'), '[]')
    expect(readHealth(io)).toEqual(emptyHealth)
    expect((await checkHealth(io)).servers).toEqual({ a: { opencode: { status: 'connected', at: '2026-11-08T10:00:00.000Z' } } })
  })

  it('keeps what was there where its folder can’t be written to, and never throws', async () => {
    const parent = mkdtempSync(join(tmpdir(), 'althar-health-'))
    // A file where its folder would be.
    writeFileSync(join(parent, 'profile'), 'not a folder')
    const { io } = agents({ claude: { code: 0, output: 'a: b - ✓ Connected' } }, join(parent, 'profile'))
    expect(await checkHealth(io)).toEqual(emptyHealth)
    expect(() => noteServerStatus(io, 'claude', 'a', 'failed', 'boom')).not.toThrow()
  })

  it('keeps what a session said of a server as it worked, with a failure’s words, and what a check says after', async () => {
    const answers: Record<string, Answer> = {}
    const { io, later } = agents(answers)
    noteServerStatus(io, 'claude', 'notion', 'failed', '  MCP server notion failed to start:\n Connection closed ')
    noteServerStatus(io, 'claude', 'linear', 'needs-auth', 'Sign in to linear')
    noteServerStatus(io, 'claude', 'github', 'pending')
    noteServerStatus(io, 'claude', 'github', 'disabled')
    const kept: HealthRecord = readHealth(io)
    expect(kept).toEqual({
      checkedAt: null,
      servers: {
        notion: {
          claude: { status: 'failed', why: 'MCP server notion failed to start: Connection closed', at: '2026-11-08T10:00:00.000Z' },
        },
        linear: { claude: { status: 'needs-auth', at: '2026-11-08T10:00:00.000Z' } },
      },
    })
    later(HOUR)
    answers['claude'] = { code: 0, output: 'notion: https://n (HTTP) - ✓ Connected' }
    expect((await checkHealth(io)).servers).toEqual({ notion: { claude: { status: 'connected', at: '2026-11-08T11:00:00.000Z' } } })
    // One session's word on top of a check's, the rest kept.
    noteServerStatus(io, 'codex', 'notion', 'connected')
    expect(Object.keys(readHealth(io).servers['notion'] ?? {})).toEqual(['claude', 'codex'])
    expect(JSON.parse(readFileSync(join(io.folder, 'mcp-health.json'), 'utf8')).checkedAt).toBe('2026-11-08T11:00:00.000Z')
  })
})
