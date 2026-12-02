import { describe, expect, it } from 'vitest'

import { parseClaudeList, parseCodexJson, parseCodexTable, parseOpenCodeList } from '../../src/servers/serverKeepers'

/*
 * How the person's servers stand in each of their agents, as each agent's own list command prints it (its keeper's
 * `list`): each reader against what each prints, as Claude Code 2.1, Codex 0.166 and OpenCode print it, and older forms.
 */

const ESC = '\u001b'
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

describe('Claude Code’s list', () => {
  it('reads each server’s status, the reason a start failed, and the last " - " as its status', () => {
    const found = parseClaudeList(CLAUDE)!
    expect(Object.fromEntries(found)).toEqual({
      linear: { status: 'needs-auth' },
      playwright: { status: 'connected' },
      notion: { status: 'failed' },
      bogus: { status: 'failed', why: 'ENOENT: Executable not found in $PATH: "definitely-not-a-command"' },
      remote: { status: 'failed', why: 'HTTP 502: Streamable HTTP error: Error POSTing to endpoint: upstream went away' },
      github: { status: 'connected' },
      'claude.ai Gmail': { status: 'unknown' },
      odd: { status: 'unknown' },
    })
  })

  it('reads it through the colours a terminal gives it', () => {
    const coloured = `${ESC}[1mlinear${ESC}[22m: https://mcp.linear.app/mcp (HTTP) - ${ESC}[33m⚠ Needs authentication${ESC}[39m\r\n`
    expect(Object.fromEntries(parseClaudeList(coloured)!)).toEqual({ linear: { status: 'needs-auth' } })
  })

  it('keeps the person’s own server over a plugin’s of the same name, either way round', () => {
    const plugin = 'plugin:x:github: https://a (HTTP) - ✗ Failed to connect'
    const own = 'github: https://b (HTTP) - ✓ Connected'
    expect(parseClaudeList(`${own}\n${plugin}`)?.get('github')).toEqual({ status: 'connected' })
    expect(parseClaudeList(`${plugin}\n${own}`)?.get('github')).toEqual({ status: 'connected' })
  })

  it('adds a reason’s next line to a failure, and not to one that started', () => {
    const found = parseClaudeList('a: b - ✗ Failed to connect — first\n  second\nc: d - ✓ Connected\n  not a reason')!
    expect(found.get('a')).toEqual({ status: 'failed', why: 'first second' })
    expect(found.get('c')).toEqual({ status: 'connected' })
    // A plugin named with nothing after its last colon keeps that as its name.
    expect(parseClaudeList('plugin:: c - ✓ Connected')?.get('plugin:')).toEqual({ status: 'connected' })
  })

  it('cuts a long reason to 300 characters', () => {
    const why = parseClaudeList(`a: b - ✗ Failed to connect — ${'x'.repeat(400)}`)?.get('a')?.why ?? ''
    expect(why).toHaveLength(300)
    expect(why.endsWith('…')).toBe(true)
  })

  it('reads an empty list as none, and garbage as nothing readable', () => {
    expect(parseClaudeList('No MCP servers configured. Use `claude mcp add` to add a server.\n')?.size).toBe(0)
    expect(parseClaudeList('')).toBeUndefined()
    expect(parseClaudeList('Segmentation fault\n\u0000\u0001')).toBeUndefined()
  })
})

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

describe('Codex’s list', () => {
  it('reads a sign-in it needs, and nothing of a start it didn’t try', () => {
    expect(Object.fromEntries(parseCodexJson(CODEX_JSON)!)).toEqual({
      bogus: { status: 'unknown', signIn: 'none' },
      linear: { status: 'needs-auth' },
      tok: { status: 'unknown', signIn: 'yes' },
      oauth: { status: 'unknown', signIn: 'yes' },
      later: { status: 'unknown' },
      bare: { status: 'unknown' },
    })
    expect(parseCodexJson('[]')?.size).toBe(0)
    expect(parseCodexJson('{"servers": []}')).toBeUndefined()
    expect(parseCodexJson('garbage')).toBeUndefined()
  })

  it('reads the table an older Codex prints, by its columns', () => {
    const table = [
      'Name   Command                   Args   Env  Cwd  Status   Auth       ',
      'bogus  definitely-not-a-command  a - b  -    -    enabled  Unsupported',
      '',
      'Name    Url                           Bearer Token Env Var  Status   Auth         ',
      'linear  https://mcp.linear.app/mcp    -                     enabled  Not logged in',
      'tok     https://example.invalid/mcp2  X_TOKEN               enabled  Bearer token ',
      '        https://orphan.invalid         -                     enabled  Unsupported  ',
      '',
      'Name  Command  Args',
      'old   x        -',
    ].join('\n')
    expect(Object.fromEntries(parseCodexTable(table)!)).toEqual({
      bogus: { status: 'unknown', signIn: 'none' },
      linear: { status: 'needs-auth' },
      tok: { status: 'unknown', signIn: 'yes' },
      old: { status: 'unknown' },
    })
    expect(parseCodexTable('No MCP servers configured yet. Try `codex mcp add my-tool -- my-command`.')?.size).toBe(0)
    expect(parseCodexTable('panic at the disco')).toBeUndefined()
  })
})

describe('OpenCode’s list', () => {
  it('reads each server’s mark and words, as OpenCode prints them now', () => {
    const list = [
      '✓ github  connected',
      '⚠ linear  needs authentication',
      '✗ notion  failed: Connection closed',
      '  by the server',
      '○ off     disabled',
    ]
    expect(Object.fromEntries(parseOpenCodeList(list.join('\n'))!)).toEqual({
      github: { status: 'connected' },
      linear: { status: 'needs-auth' },
      notion: { status: 'failed', why: 'Connection closed by the server' },
      off: { status: 'unknown' },
    })
  })

  it('reads the framed list an older OpenCode drew, in colour', () => {
    const list = [
      `${ESC}[90m┌${ESC}[39m  MCP Servers`,
      '│',
      `●  ${ESC}[32m✓${ESC}[39m github ${ESC}[90mconnected${ESC}[39m`,
      '│      npx -y @github/github-mcp-server',
      '│',
      '●  ⚠ linear needs authentication',
      '│',
      '●  ✗ notion failed',
      '│      MCP error -32000: Connection closed',
      '│',
      '└  3 server(s)',
    ]
    expect(Object.fromEntries(parseOpenCodeList(list.join('\n'))!)).toEqual({
      github: { status: 'connected' },
      linear: { status: 'needs-auth' },
      notion: { status: 'failed', why: 'MCP error -32000: Connection closed' },
    })
  })

  it('reads an empty list as none, and garbage as nothing readable', () => {
    expect(parseOpenCodeList('No MCP servers configured\n')?.size).toBe(0)
    expect(parseOpenCodeList('┌  MCP Servers\n│\n▲  No MCP servers configured\n└  Done')?.size).toBe(0)
    expect(parseOpenCodeList('Error: Server process exited with code 1\n    at spawn (unknown)')).toBeUndefined()
  })
})
