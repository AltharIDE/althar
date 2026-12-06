import { join } from 'node:path'

import { assert, describe, expect, it } from '@effect/vitest'

import { SYNCED_AGENTS, type ServerSpec } from '../../src/servers/agentServers'
import {
  claudeJson,
  codexArgs,
  eachSynced,
  keeperOf,
  openCodeEntry,
  parseClaudeList,
  parseCodexTable,
} from '../../src/servers/serverKeepers'

/*
 * How each of the person's agents keeps its MCP servers and skills, as the runtime's sync asks its keeper rather than its
 * name (docs/plans/refactor.md, 3.3): the commands each is run with, which is edited in place, what each refuses and how
 * each is listed, each as the runtime did it by name before.
 */

const plain: ServerSpec = { name: 'tool', transport: 'stdio', command: 'tool', args: ['--fast'] }
const web: ServerSpec = { name: 'web', transport: 'http', url: 'https://web.example', tokenVariable: 'WEB_TOKEN' }

describe('each agent’s keeper of its servers', () => {
  it('adds, takes out and signs in a server through Claude Code’s and Codex’s own commands, at the user’s scope for Claude Code', () => {
    const claude = keeperOf('claude')
    assert.strictEqual(claude.program, 'claude')
    assert.strictEqual(claude.keeps.kind, 'command')
    if (claude.keeps.kind !== 'command') return
    assert.deepStrictEqual(claude.keeps.add(plain), ['mcp', 'add-json', '--scope', 'user', 'tool', JSON.stringify(claudeJson(plain))])
    assert.deepStrictEqual(claude.keeps.remove('tool'), ['mcp', 'remove', '--scope', 'user', 'tool'])
    assert.deepStrictEqual(claude.keeps.login('web'), ['mcp', 'login', 'web'])
    const codex = keeperOf('codex')
    assert.strictEqual(codex.program, 'codex')
    assert.strictEqual(codex.keeps.kind, 'command')
    if (codex.keeps.kind !== 'command') return
    assert.deepStrictEqual(codex.keeps.add(web), codexArgs(web))
    assert.deepStrictEqual(codex.keeps.remove('tool'), ['mcp', 'remove', 'tool'])
    assert.deepStrictEqual(codex.keeps.login('web'), ['mcp', 'login', 'web'])
  })

  it('edits OpenCode’s file in place, under `mcp`, from a file of its schema where there is none', () => {
    const openCode = keeperOf('opencode')
    assert.strictEqual(openCode.program, 'opencode')
    assert.strictEqual(openCode.keeps.kind, 'file')
    if (openCode.keeps.kind !== 'file') return
    assert.strictEqual(openCode.keeps.under, 'mcp')
    assert.deepStrictEqual(openCode.keeps.entry(plain), openCodeEntry(plain))
    assert.strictEqual(openCode.keeps.fresh, '{\n  "$schema": "https://opencode.ai/config.json"\n}\n')
  })

  it('names each agent, and the file it keeps its servers in', () => {
    assert.deepStrictEqual(
      SYNCED_AGENTS.map((agent) => [keeperOf(agent).name, keeperOf(agent).file]),
      [
        ['Claude Code', '~/.claude.json'],
        ['Codex', '~/.codex/config.toml'],
        ['OpenCode', '~/.config/opencode/opencode.json'],
      ],
    )
  })

  it('has only Codex refuse a way a server is set up, and say what its own command leaves of one', () => {
    const sse: ServerSpec = { name: 'old', transport: 'sse', url: 'https://old.example' }
    assert.strictEqual(keeperOf('codex').cant?.(sse), 'sse')
    assert.strictEqual(keeperOf('codex').cant?.({ ...web, headers: { 'X-Key': 'value' } }), 'headers')
    assert.strictEqual(keeperOf('codex').cant?.({ ...plain, env: { KEY: '${KEY}' } }), 'reference')
    assert.isUndefined(keeperOf('codex').cant?.(plain))
    assert.isUndefined(keeperOf('claude').cant)
    assert.isUndefined(keeperOf('opencode').cant)
    assert.deepStrictEqual(
      keeperOf('codex').writes?.({
        name: 'web',
        transport: 'http',
        url: 'https://web.example',
        headers: { Authorization: 'Bearer ${WEB}' },
      }),
      {
        name: 'web',
        transport: 'http',
        url: 'https://web.example',
        tokenVariable: 'WEB',
      },
    )
    assert.isUndefined(keeperOf('claude').writes)
    assert.isUndefined(keeperOf('opencode').writes)
  })

  it('shows a server in each agent’s file as it writes it there, a line at a time', () => {
    const named: ServerSpec = { ...web, headers: { 'X-Team': '${TEAM}' }, off: true }
    assert.deepStrictEqual(keeperOf('claude').lines(plain), [
      '"tool": {',
      '  "type": "stdio",',
      '  "command": "tool",',
      '  "args": [',
      '    "--fast"',
      '  ]',
      '}',
    ])
    assert.deepStrictEqual(keeperOf('codex').lines({ ...named, name: 'my web' }), [
      '[mcp_servers."my web"]',
      'url = "https://web.example"',
      'bearer_token_env_var = "WEB_TOKEN"',
      'enabled = false',
      '',
      '[mcp_servers."my web".http_headers]',
      'X-Team = "${TEAM}"',
    ])
    assert.deepStrictEqual(keeperOf('opencode').lines(named), [
      '"web": {',
      '  "type": "remote",',
      '  "url": "https://web.example",',
      '  "headers": {',
      '    "X-Team": "{env:TEAM}",',
      '    "Authorization": "Bearer {env:WEB_TOKEN}"',
      '  },',
      '  "enabled": false',
      '}',
    ])
  })

  it('lists each agent’s servers by its own command, an older Codex by its table where it refuses `--json`', () => {
    assert.deepStrictEqual(
      keeperOf('claude').list.asks.map((ask) => ask.args),
      [['mcp', 'list']],
    )
    assert.deepStrictEqual(
      keeperOf('codex').list.asks.map((ask) => ask.args),
      [
        ['mcp', 'list', '--json'],
        ['mcp', 'list'],
      ],
    )
    assert.isTrue(keeperOf('codex').list.older?.test("error: unexpected argument '--json' found"))
    assert.isFalse(keeperOf('codex').list.older?.test('error: not logged in'))
    assert.isUndefined(keeperOf('claude').list.older)
    assert.deepStrictEqual(
      keeperOf('opencode').list.asks.map((ask) => ask.args),
      [['mcp', 'list']],
    )
    // Codex's JSON, else its table, from what `--json` printed.
    const table = 'Name  Command  Args  Env  Status  Auth\ngithub  gh  mcp  -  enabled  Unsupported\n'
    assert.deepStrictEqual(keeperOf('codex').list.asks[0]?.read(table), parseCodexTable(table))
    assert.deepStrictEqual(
      keeperOf('claude').list.asks[0]?.read('github: gh mcp - ✓ Connected'),
      parseClaudeList('github: gh mcp - ✓ Connected'),
    )
  })

  it('reads skills from each agent’s own folder, OpenCode from the others’ too, and plugins’ and a repository’s where each does', () => {
    const home = '/Users/dana'
    assert.deepStrictEqual(
      eachSynced((agent) => keeperOf(agent).skills.at(home, {})),
      {
        claude: join(home, '.claude', 'skills'),
        codex: join(home, '.agents', 'skills'),
        opencode: join(home, '.config', 'opencode', 'skills'),
      },
    )
    assert.strictEqual(keeperOf('opencode').skills.at(home, { XDG_CONFIG_HOME: '/config' }), join('/config', 'opencode', 'skills'))
    assert.deepStrictEqual(
      eachSynced((agent) => keeperOf(agent).skills.named),
      { claude: '~/.claude/skills', codex: '~/.agents/skills', opencode: '~/.config/opencode/skills' },
    )
    assert.deepStrictEqual(
      eachSynced((agent) => keeperOf(agent).skills.alsoReads),
      { claude: [], codex: [], opencode: ['claude', 'codex'] },
    )
    assert.deepStrictEqual(
      eachSynced((agent) => keeperOf(agent).skills.plugins),
      { claude: true, codex: false, opencode: false },
    )
    assert.deepStrictEqual(
      eachSynced((agent) => keeperOf(agent).skills.repository),
      { claude: true, codex: false, opencode: true },
    )
  })
})

describe('each agent’s way of writing a server', () => {
  const remote: ServerSpec = {
    name: 'api',
    transport: 'http',
    url: 'https://api.example/mcp',
    headers: { Authorization: 'Bearer {env:API_TOKEN}', 'X-Team': 'web' },
  }
  const local: ServerSpec = { name: 'tool', transport: 'stdio', command: 'tool', args: ['--fast'], env: { MODE: '$MODE', LEVEL: 'two' } }

  it('is Claude Code’s add-json, with references written its way', () => {
    expect(claudeJson(local)).toEqual({ type: 'stdio', command: 'tool', args: ['--fast'], env: { MODE: '${MODE}', LEVEL: 'two' } })
    expect(claudeJson({ name: 'bare', transport: 'stdio', command: 'bare' })).toEqual({ type: 'stdio', command: 'bare', args: [] })
    expect(claudeJson(remote)).toEqual({
      type: 'http',
      url: 'https://api.example/mcp',
      headers: { Authorization: 'Bearer ${API_TOKEN}', 'X-Team': 'web' },
    })
    expect(claudeJson({ name: 'b', transport: 'http', url: 'https://b.example/mcp', tokenVariable: 'B_TOKEN' })).toEqual({
      type: 'http',
      url: 'https://b.example/mcp',
      headers: { Authorization: 'Bearer ${B_TOKEN}' },
    })
    expect(claudeJson({ name: 'c', transport: 'sse', url: 'https://c.example/sse' })).toEqual({ type: 'sse', url: 'https://c.example/sse' })
  })

  it('is Codex’s mcp add, with a bearer token by its variable', () => {
    expect(codexArgs(local)).toEqual(['mcp', 'add', 'tool', '--env', 'MODE=$MODE', '--env', 'LEVEL=two', '--', 'tool', '--fast'])
    expect(codexArgs({ name: 'bare', transport: 'stdio' })).toEqual(['mcp', 'add', 'bare', '--', ''])
    expect(codexArgs(remote)).toEqual(['mcp', 'add', 'api', '--url', 'https://api.example/mcp', '--bearer-token-env-var', 'API_TOKEN'])
    expect(codexArgs({ name: 'l', transport: 'http', url: 'https://l.example/mcp', headers: { authorization: 'Bearer ${L}' } })).toEqual([
      'mcp',
      'add',
      'l',
      '--url',
      'https://l.example/mcp',
      '--bearer-token-env-var',
      'L',
    ])
    expect(codexArgs({ name: 'n', transport: 'http' })).toEqual(['mcp', 'add', 'n', '--url', ''])
  })

  it('is OpenCode’s entry, with references written its way', () => {
    expect(openCodeEntry(local)).toEqual({ type: 'local', command: ['tool', '--fast'], environment: { MODE: '{env:MODE}', LEVEL: 'two' } })
    expect(openCodeEntry({ name: 'bare', transport: 'stdio' })).toEqual({ type: 'local', command: [''] })
    expect(openCodeEntry(remote)).toEqual({
      type: 'remote',
      url: 'https://api.example/mcp',
      headers: { Authorization: 'Bearer {env:API_TOKEN}', 'X-Team': 'web' },
    })
    expect(openCodeEntry({ name: 'b', transport: 'http', url: 'https://b.example/mcp', tokenVariable: 'B_TOKEN' })).toEqual({
      type: 'remote',
      url: 'https://b.example/mcp',
      headers: { Authorization: 'Bearer {env:B_TOKEN}' },
    })
    expect(openCodeEntry({ name: 'c', transport: 'http', url: 'https://c.example/mcp' })).toEqual({
      type: 'remote',
      url: 'https://c.example/mcp',
    })
  })
})
