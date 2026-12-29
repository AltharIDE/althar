import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, describe, expect, it } from 'vitest'

import { altharToolOf, mcpCallInInput, mcpCallOf } from '../../src/servers/mcpCalls'
import {
  agentServers,
  asWritten,
  claudeServersIn,
  codexServersIn,
  isReference,
  openCodeServersIn,
  parseJsonc,
  referenceOf,
  repositoryServers,
  runsOf,
  sameServer,
  type ServerSpec,
  setUpOf,
  serverFiles,
} from '../../src/servers/agentServers'

describe('the person’s agents’ settings, read', () => {
  it('reads JSON with comments and trailing commas, keeping what looks like a comment inside a string', () => {
    expect(
      parseJsonc('{\n  // a note\n  "url": "https://example.com/mcp", /* another */\n  "quote": "a \\"//\\" b",\n  "list": [1, 2,],\n}'),
    ).toEqual({ url: 'https://example.com/mcp', quote: 'a "//" b', list: [1, 2] })
    expect(parseJsonc('{ "mcp": { oops')).toBeUndefined()
  })

  it('reads a tool’s name in each agent’s form, and quickly however long a name it is given', () => {
    expect(mcpCallOf('mcp__my_server__merge_pull_request')).toEqual({ server: 'my_server', tool: 'merge_pull_request' })
    expect(mcpCallOf('mcp.linear.update_issue')).toEqual({ server: 'linear', tool: 'update_issue' })
    expect(mcpCallOf(`mcp__-__${'-__-'.repeat(20_000)}`)).toEqual({ server: '-', tool: '-__-'.repeat(20_000) })
    expect(mcpCallOf('mcp__a b__c')).toBeUndefined()
  })

  it('names a call to Althar’s own server by its tool there, which is no one else’s MCP call', () => {
    expect(altharToolOf('Draft', { claudeCode: { toolName: 'mcp__althar__draft_task' } })).toBe('draft_task')
    expect(mcpCallOf('Draft', { claudeCode: { toolName: 'mcp__althar__draft_task' } })).toBeUndefined()
    expect(altharToolOf('mcp.althar.propose_plan')).toBe('propose_plan')
    expect(altharToolOf('althar.propose_plan')).toBe('propose_plan')
    // Claude Code's bridge titles a call by server and tool (claude-agent-acp 0.113.0).
    expect(altharToolOf('althar: report_review')).toBe('report_review')
    expect(altharToolOf('althar: rm -rf src')).toBeUndefined()
    expect(altharToolOf('mcp__linear__update_issue')).toBeUndefined()
    expect(altharToolOf('Read file.ts')).toBeUndefined()
  })

  it('reads the call Codex’s bridge asks for from the input it shapes, whatever its title says', () => {
    // codex-acp 2.13.0: kind `execute`, titled `althar: report_review`, nothing in `_meta`.
    const asked = { server: 'althar', tool: 'report_review', arguments: { verdict: 'pass' } }
    expect(altharToolOf('althar: report_review', undefined, asked)).toBe('report_review')
    expect(mcpCallOf('althar: report_review', undefined, asked)).toBeUndefined()
    const theirs = { server: 'linear', tool: 'update_issue', arguments: {} }
    expect(mcpCallOf('linear: update_issue', undefined, theirs)).toEqual({ server: 'linear', tool: 'update_issue' })
    // A title that names Althar's tool doesn't make another server's call one.
    expect(altharToolOf('althar: report_review', undefined, theirs)).toBeUndefined()
    // A command's input is never a call, whatever else it holds.
    expect(mcpCallInInput({ command: 'rm -rf src', server: 'althar', tool: 'report_review' })).toBeUndefined()
    expect(mcpCallInInput({ server: 'a b', tool: 'x' })).toBeUndefined()
    expect(mcpCallInInput(['althar', 'report_review'])).toBeUndefined()
  })

  it('takes a token named each agent’s way as the same set-up', () => {
    expect(
      sameServer(
        { name: 'api', transport: 'http', url: 'https://api.example/mcp', headers: { Authorization: 'Bearer ${ONE}' } },
        { name: 'api', transport: 'http', url: 'https://api.example/mcp', tokenVariable: 'ONE' },
      ),
    ).toBe(true)
    expect(
      sameServer(
        { name: 'a', transport: 'stdio', command: 'a', env: { MODE: 'one' } },
        { name: 'a', transport: 'stdio', command: 'a', env: { MODE: 'two' } },
      ),
    ).toBe(false)
  })
})

describe('each agent’s servers, read into one shape', () => {
  const homes: string[] = []
  const home = () => {
    const dir = mkdtempSync(join(tmpdir(), 'althar-servers-'))
    homes.push(dir)
    return dir
  }
  const put = (path: string, text: string) => {
    mkdirSync(join(path, '..'), { recursive: true })
    writeFileSync(path, text)
  }
  afterEach(() => {
    for (const dir of homes.splice(0)) rmSync(dir, { recursive: true, force: true })
  })

  it('reads Claude Code’s servers: a command, an address over HTTP or SSE, and skips what is neither', () => {
    expect(
      claudeServersIn({
        mcpServers: {
          local: { command: 'npx', args: ['-y', 'x'], env: { A: '1', B: 2 } },
          web: { url: 'https://a.example/mcp', headers: { Authorization: 'Bearer ${T}' } },
          stream: { type: 'sse', url: 'https://b.example/sse' },
          empty: {},
          bad: 'nope',
        },
      }),
    ).toEqual([
      { name: 'local', transport: 'stdio', command: 'npx', args: ['-y', 'x'], env: { A: '1' } },
      { name: 'web', transport: 'http', url: 'https://a.example/mcp', headers: { Authorization: 'Bearer ${T}' } },
      { name: 'stream', transport: 'sse', url: 'https://b.example/sse' },
    ])
    expect(claudeServersIn(undefined)).toEqual([])
  })

  it('reads Codex’s servers, with the ones it has turned off', () => {
    expect(
      codexServersIn({
        mcp_servers: {
          web: { url: 'https://a.example/mcp', bearer_token_env_var: 'TOKEN', http_headers: { X: 'y' }, enabled: false },
          local: { command: 'run', args: ['a'], env: { K: 'v' } },
          empty: {},
          bad: 3,
        },
      }),
    ).toEqual([
      { name: 'web', transport: 'http', url: 'https://a.example/mcp', tokenVariable: 'TOKEN', headers: { X: 'y' }, off: true },
      { name: 'local', transport: 'stdio', command: 'run', args: ['a'], env: { K: 'v' } },
    ])
  })

  it('reads OpenCode’s servers: a command as one list, or a remote address', () => {
    expect(
      openCodeServersIn({
        mcp: {
          remote: { type: 'remote', url: 'https://a.example/mcp', headers: { X: 'y' }, enabled: false },
          local: { type: 'local', command: ['bunx', 'a', 'b'], environment: { K: 'v' } },
          bare: { command: ['solo'] },
          empty: { command: [] },
          bad: 1,
        },
      }),
    ).toEqual([
      { name: 'remote', transport: 'http', url: 'https://a.example/mcp', headers: { X: 'y' }, off: true },
      { name: 'local', transport: 'stdio', command: 'bunx', args: ['a', 'b'], env: { K: 'v' } },
      { name: 'bare', transport: 'stdio', command: 'solo' },
    ])
  })

  it('finds each agent’s file where its folder is moved, and where it is not', () => {
    const homeDir = home()
    const plain = serverFiles({ homeDir })
    expect(plain.claude).toEqual({ file: '~/.claude.json', path: join(homeDir, '.claude.json') })
    expect(plain.codex).toEqual({ file: '~/.codex/config.toml', path: join(homeDir, '.codex', 'config.toml') })
    expect(plain.opencode.path).toBe(join(homeDir, '.config', 'opencode', 'opencode.json'))
    const elsewhere = home()
    const codexHome = join(elsewhere, 'codex')
    const xdgHome = join(elsewhere, 'xdg')
    const moved = serverFiles({
      homeDir,
      env: { CLAUDE_CONFIG_DIR: join(homeDir, 'c'), CODEX_HOME: codexHome, XDG_CONFIG_HOME: xdgHome },
    })
    expect(moved.claude).toEqual({ file: '~/c/.claude.json', path: join(homeDir, 'c', '.claude.json') })
    expect(moved.codex).toEqual({ file: join(codexHome, 'config.toml'), path: join(codexHome, 'config.toml') })
    expect(moved.opencode.path).toBe(join(xdgHome, 'opencode', 'opencode.json'))
  })

  it('reads each agent’s file from disk, and says what it could not read', () => {
    const homeDir = home()
    expect(agentServers('claude', { homeDir })).toMatchObject({ servers: [] })
    expect(agentServers('claude', { homeDir }).problem).toBeUndefined()

    put(join(homeDir, '.claude.json'), JSON.stringify({ mcpServers: { a: { command: 'a' } } }))
    expect(agentServers('claude', { homeDir }).servers).toEqual([{ name: 'a', transport: 'stdio', command: 'a' }])
    put(join(homeDir, '.claude.json'), '{ nope')
    expect(agentServers('claude', { homeDir }).problem).toBe('it isn’t JSON Althar can read')

    put(join(homeDir, '.codex', 'config.toml'), '[mcp_servers.b]\ncommand = "b"\n')
    expect(agentServers('codex', { homeDir }).servers).toEqual([{ name: 'b', transport: 'stdio', command: 'b' }])
    put(join(homeDir, '.codex', 'config.toml'), 'a = 1\nb = = 2\n')
    expect(agentServers('codex', { homeDir }).problem).toMatch(/^it (has a mistake on line \d+|isn’t TOML Althar can read)$/)

    const config = join(homeDir, '.config', 'opencode')
    put(join(config, 'opencode.jsonc'), '{ // note\n "mcp": { "c": { "command": ["c"], }, }, }')
    const found = agentServers('opencode', { homeDir })
    expect(found.servers).toEqual([{ name: 'c', transport: 'stdio', command: 'c' }])
    expect(found.file).toBe('~/.config/opencode/opencode.jsonc')
    put(join(config, 'opencode.jsonc'), '{ oops')
    expect(agentServers('opencode', { homeDir }).problem).toBe('it isn’t JSON Althar can read')
  })

  it('reads a repository’s own .mcp.json, and nothing where it is missing or broken', async () => {
    const root = home()
    expect(await repositoryServers(root)).toEqual([])
    put(join(root, '.mcp.json'), '{ nope')
    expect(await repositoryServers(root)).toEqual([])
    put(join(root, '.mcp.json'), JSON.stringify({ mcpServers: { r: { url: 'https://r.example' } } }))
    expect(await repositoryServers(root)).toEqual([{ name: 'r', transport: 'http', url: 'https://r.example', cwd: root }])
  })

  it('tells a reference to a variable from a secret, and what a server runs', () => {
    for (const ref of ['${A_1}', '{env:A_1}', '$A_1']) {
      expect(isReference(ref)).toBe(true)
      expect(referenceOf(ref)).toBe('A_1')
    }
    expect(isReference('sk-secret')).toBe(false)
    expect(referenceOf('sk-secret')).toBeUndefined()
    expect(runsOf({ name: 'a', transport: 'stdio', command: 'npx', args: ['-y', 'x'] })).toBe('npx -y x')
    expect(runsOf({ name: 'a', transport: 'http', url: 'https://a.example' })).toBe('https://a.example')
    expect(runsOf({ name: 'a', transport: 'stdio' })).toBe('')
  })

  it('takes a server as written only while it is set up the same and not turned off', () => {
    const written = { name: 'a', transport: 'http', url: 'https://a.example', headers: { authorization: 'Bearer ${T}' } } as const
    expect(sameServer(written, { ...written, transport: 'sse', headers: { Authorization: 'Bearer {env:T}' } })).toBe(true)
    expect(asWritten(written, written)).toBe(true)
    expect(asWritten({ ...written, off: true }, written)).toBe(false)
  })
})

describe('a server’s set-up, as a choice about it is kept', () => {
  const markOf = (spec: ServerSpec) => setUpOf(spec, 'the-workspace’s')
  const stdio: ServerSpec = { name: 'docs', transport: 'stdio', command: 'docs-mcp', args: ['--serve'], env: { A: '1', B: '2' } }
  const remote: ServerSpec = { name: 'docs', transport: 'http', url: 'https://docs.example.test/mcp', headers: { 'X-One': '1' } }

  it('is another for anything that changes what a session runs, where two agents’ files would read alike', () => {
    // A session is given an HTTP server and not an SSE one.
    expect(sameServer(remote, { ...remote, transport: 'sse' })).toBe(true)
    expect(markOf(remote)).not.toBe(markOf({ ...remote, transport: 'sse' }))
    // A variable's name reaches the program in the case it is written in.
    const variable = (name: string): ServerSpec => ({ ...stdio, env: { [name]: 'x' } })
    expect(sameServer(variable('Authorization'), variable('AUTHORIZATION'))).toBe(true)
    expect(markOf(variable('Authorization'))).not.toBe(markOf(variable('AUTHORIZATION')))
    for (const other of [
      { command: 'docs-other' },
      { args: ['--serve', '-x'] },
      { args: ['--serve -x'] },
      { env: { A: '1', B: '3' } },
      { cwd: '/elsewhere' },
    ])
      expect(markOf({ ...stdio, ...other })).not.toBe(markOf(stdio))
    expect(markOf({ ...remote, headers: { 'X-One': '2' } })).not.toBe(markOf(remote))
  })

  it('is another in another workspace, so one read by a client confirms no guess at what it was made of', () => {
    expect(setUpOf(stdio, 'another’s')).not.toBe(markOf(stdio))
  })

  it('is the same whatever order its variables are written in', () => {
    expect(markOf({ ...stdio, env: { B: '2', A: '1' } })).toBe(markOf(stdio))
  })
})
