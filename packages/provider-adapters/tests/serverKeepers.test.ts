import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'

import { SYNCED_AGENTS, type ServerSpec } from '../src/agentServers'
import { claudeJson, codexArgs, eachSynced, keeperOf, openCodeEntry, parseClaudeList, parseCodexTable } from '../src/serverKeepers'

/*
 * How each of the person's agents keeps its MCP servers and skills, as the runtime's sync asks its keeper rather than its
 * name (docs/plans/refactor.md, 3.3): the commands each is run with, which is edited in place, what each refuses and how
 * each is listed, each as the runtime did it by name before.
 */

const local: ServerSpec = { name: 'tool', transport: 'stdio', command: 'tool', args: ['--fast'] }
const remote: ServerSpec = { name: 'web', transport: 'http', url: 'https://web.example', tokenVariable: 'WEB_TOKEN' }

describe('each agent’s keeper of its servers', () => {
  it('adds, takes out and signs in a server through Claude Code’s and Codex’s own commands, at the user’s scope for Claude Code', () => {
    const claude = keeperOf('claude')
    assert.strictEqual(claude.program, 'claude')
    assert.strictEqual(claude.keeps.kind, 'command')
    if (claude.keeps.kind !== 'command') return
    assert.deepStrictEqual(claude.keeps.add(local), ['mcp', 'add-json', '--scope', 'user', 'tool', JSON.stringify(claudeJson(local))])
    assert.deepStrictEqual(claude.keeps.remove('tool'), ['mcp', 'remove', '--scope', 'user', 'tool'])
    assert.deepStrictEqual(claude.keeps.login('web'), ['mcp', 'login', 'web'])
    const codex = keeperOf('codex')
    assert.strictEqual(codex.program, 'codex')
    assert.strictEqual(codex.keeps.kind, 'command')
    if (codex.keeps.kind !== 'command') return
    assert.deepStrictEqual(codex.keeps.add(remote), codexArgs(remote))
    assert.deepStrictEqual(codex.keeps.remove('tool'), ['mcp', 'remove', 'tool'])
    assert.deepStrictEqual(codex.keeps.login('web'), ['mcp', 'login', 'web'])
  })

  it('edits OpenCode’s file in place, under `mcp`, from a file of its schema where there is none', () => {
    const openCode = keeperOf('opencode')
    assert.strictEqual(openCode.program, 'opencode')
    assert.strictEqual(openCode.keeps.kind, 'file')
    if (openCode.keeps.kind !== 'file') return
    assert.strictEqual(openCode.keeps.under, 'mcp')
    assert.deepStrictEqual(openCode.keeps.entry(local), openCodeEntry(local))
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
    assert.strictEqual(keeperOf('codex').cant?.({ ...remote, headers: { 'X-Key': 'value' } }), 'headers')
    assert.strictEqual(keeperOf('codex').cant?.({ ...local, env: { KEY: '${KEY}' } }), 'reference')
    assert.isUndefined(keeperOf('codex').cant?.(local))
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
