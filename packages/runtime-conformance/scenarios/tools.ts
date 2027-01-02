import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'

import type { Scenario } from '../src/index'

/*
 * The person's own servers and skills, in a home of the run's own whose agents' commands are scripts: each writes its file as
 * the agent does, as far as these scenarios ask, so none installed on this computer is ever run. Each ends before the two
 * minutes after which finished tasks' folders go.
 */

const CLAUDE = `#!/usr/bin/env node
const fs = require('node:fs')
const [verb, ask, , , name, json] = process.argv.slice(2)
if (verb === '-p') process.exit(1)
if (ask === 'list') {
  console.log('linear: https://linear.example/mcp (HTTP) - ⚠ Needs authentication\\nbooks: books-mcp - ✓ Connected')
  process.exit(0)
}
const file = process.env.HOME + '/.claude.json'
const config = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : {}
config.mcpServers = { ...config.mcpServers }
if (ask === 'remove') delete config.mcpServers[name]
else config.mcpServers[name] = JSON.parse(json)
fs.writeFileSync(file, JSON.stringify(config, null, 2))
`

/** Codex's, which can't write one called `stuck`. */
const CODEX = `#!/usr/bin/env node
const fs = require('node:fs')
const [verb, ask, name, ...rest] = process.argv.slice(2)
if (verb === 'app-server') process.exit(1)
if (ask === 'list') {
  console.log('[]')
  process.exit(0)
}
if (name === 'stuck') {
  console.error("Error: couldn't write config.toml")
  process.exit(1)
}
const file = process.env.CODEX_HOME + '/config.toml'
const text = fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : ''
const tables = text.split(/(?=^\\[)/m).filter((table) => !table.startsWith('[mcp_servers.' + name + ']'))
if (ask === 'add') {
  const runs = rest.slice(rest.indexOf('--') + 1)
  const said = rest[0] === '--url' ? ['url = ' + JSON.stringify(rest[1])] : ['command = ' + JSON.stringify(runs[0]), 'args = ' + JSON.stringify(runs.slice(1))]
  tables.push(['[mcp_servers.' + name + ']', ...said].join('\\n') + '\\n')
}
fs.mkdirSync(process.env.CODEX_HOME, { recursive: true })
fs.writeFileSync(file, tables.join(''))
`

const OPENCODE = `#!/bin/sh
echo '✗ notes  failed: Connection closed'
`

/** A server of two tools. */
const DOCS = `#!/bin/sh
read -r asked
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{}}}'
read -r asked
read -r asked
echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"a"},{"name":"b"}]}}'
read -r asked
`

/** The Codex its adapter here can drive: a copy of any other is passed over for the one it came with. */
const codexVersion = () => {
  const adapters = createRequire(createRequire(import.meta.url).resolve('@althar/provider-adapters'))
  const { dependencies } = JSON.parse(readFileSync(adapters.resolve('@agentclientprotocol/codex-acp/package.json'), 'utf8')) as {
    readonly dependencies: Readonly<Record<string, string>>
  }
  return (dependencies['@openai/codex'] ?? '').replace(/^[^\d]+/, '')
}

/** The agents' commands in the home's `bin`: Claude Code's and Codex's in packages of theirs, whose versions are read. */
export const programs = {
  '~/programs': {
    files: {
      'claude/claude': CLAUDE,
      'claude/package.json': JSON.stringify({ name: '@anthropic-ai/claude-code', version: '2.9999.0' }),
      'codex/codex': CODEX,
      'codex/package.json': JSON.stringify({ name: '@openai/codex', version: codexVersion() }),
    },
  },
  '~/bin': {
    files: { opencode: OPENCODE, 'docs-mcp': DOCS },
    links: { claude: '../programs/claude/claude', codex: '../programs/codex/codex' },
  },
}

const skill = (name: string, does = `Use when testing ${name}.`) => `---\nname: ${name}\ndescription: ${does}\n---\nDo ${name}.\n`

const shown = { call: 'GetAgentTools', with: { projectId: null } } as const

const agents = ['claude-code', 'codex', 'opencode', 'copilot']

/** What an agent on a thread has for a message that starts with `/`. */
const listed = (threadId: string, agentId: string) => ({ call: 'ListAgentCommands', with: { threadId, agentId } }) as const

/** The person's servers and skills across their agents, and Althar's own store of skills. */
export const tools: ReadonlyArray<Scenario> = [
  {
    name: 'servers added, opened out, asked how they stand and taken out of each agent',
    seed: 'opened',
    folders: programs,
    steps: [
      shown,
      {
        call: 'AddServer',
        with: { server: { name: 'docs', command: 'docs-mcp', args: ['--key', 'a b'], env: { MODE: 'x' } }, agents: ['opencode'] },
        command: 'docs',
      },
      {
        call: 'AddServer',
        with: { server: { name: 'docs', command: 'docs-mcp', args: ['--key', 'a b'], env: { MODE: 'x' } }, agents: ['opencode'] },
        command: 'docs',
      },
      { call: 'AddServer', with: { server: { name: 'docs', command: 'other' }, agents: ['claude', 'opencode'] }, refused: true },
      {
        call: 'AddServer',
        with: { server: { name: 'linear', url: 'https://linear.example/mcp' }, agents: ['claude', 'codex'] },
        as: 'device',
      },
      // One agent that can't be changed doesn't stop the others, and is said.
      { call: 'AddServer', with: { server: { name: 'stuck', command: 'stuck' }, agents: ['codex', 'claude'] }, refused: true },
      { call: 'AddServer', with: { server: { name: 'not a name', command: 'x' }, agents: ['claude'] }, refused: true },
      { call: 'AddServer', with: { server: { name: 'althar', command: 'x' }, agents: ['claude'] }, refused: true },
      { call: 'AddServer', with: { server: { name: 'both', command: 'x', url: 'https://x.example' }, agents: ['claude'] }, refused: true },
      { call: 'AddServer', with: { server: { name: 'nowhere' }, agents: ['claude'] }, refused: true },
      { call: 'AddServer', with: { server: { name: 'nobody', command: 'x' }, agents: [] }, refused: true },
      shown,
      { call: 'GetServerDetail', with: { name: 'docs', repository: null } },
      { call: 'GetServerDetail', with: { name: 'stuck', repository: null } },
      { call: 'GetServerDetail', with: { name: 'missing', repository: null }, refused: true },
      { do: 'advance', ms: 60_000 },
      { call: 'CheckServers', with: {}, command: 'checked' },
      { call: 'CheckServers', with: {}, command: 'checked' },
      shown,
      { call: 'SignInToolServer', with: { agent: 'codex', name: 'linear' } },
      { call: 'RemoveServer', with: { name: 'linear' }, command: 'removed' },
      { call: 'RemoveServer', with: { name: 'linear' }, command: 'removed' },
      { call: 'RemoveServer', with: { name: 'missing' }, refused: true },
      shown,
    ],
  },
  {
    name: 'servers kept the same in each agent, kept out of one, picked, undone and taken back',
    seed: 'opened',
    folders: {
      ...programs,
      '~': {
        files: {
          '.claude.json': `${JSON.stringify({ theme: 'dark', mcpServers: { a: { type: 'stdio', command: 'a', args: [] }, twice: { type: 'stdio', command: 'one', args: [] } } }, null, 2)}\n`,
          '.config/opencode/opencode.jsonc':
            '{\n  // Kept as it is.\n  "mcp": {\n    "twice": { "type": "local", "command": ["two"] } // theirs\n  },\n}\n',
        },
      },
    },
    steps: [
      { call: 'SetToolSync', with: { kind: 'server', on: true, takeBack: false }, command: 'on' },
      { call: 'SetToolSync', with: { kind: 'server', on: true, takeBack: false }, command: 'on' },
      shown,
      { do: 'advance', ms: 60_000 },
      { call: 'SetToolKeptOut', with: { kind: 'server', agent: 'codex', name: 'a', out: true }, as: 'device' },
      shown,
      { call: 'SetToolKeptOut', with: { kind: 'server', agent: 'codex', name: 'a', out: false } },
      // Left as each agent has it: what was written over one of the person's own is given back only by the Rust runtime.
      { call: 'PickToolWay', with: { kind: 'server', name: 'twice', way: 'apart' } },
      { do: 'advance', ms: 30_000 },
      { call: 'AddServer', with: { server: { name: 'mine', command: 'mine' }, agents: ['claude'] } },
      // The person adds one of their own, in its file: it is copied, said under Since, and undone.
      {
        byHand: [
          {
            write: '$made.~/.config/opencode/opencode.jsonc',
            text: '{\n  // Theirs.\n  "mcp": {\n    "twice": { "type": "local", "command": ["two"] },\n    "theirs": { "type": "remote", "url": "https://theirs.example/mcp" }\n  }\n}\n',
          },
        ],
      },
      { call: 'GetAgentTools', with: { projectId: null }, keep: 'since' },
      { call: 'UndoToolSync', with: { id: '$since.serverSync.since.0.id' }, command: 'undone' },
      { call: 'UndoToolSync', with: { id: '$since.serverSync.since.0.id' }, command: 'undone' },
      shown,
      { call: 'UndoToolSync', with: { id: 'no such line' } },
      { call: 'SetToolSync', with: { kind: 'server', on: false, takeBack: true } },
      shown,
    ],
  },
  {
    name: 'skills kept the same in each agent, and given to some roles',
    seed: 'opened',
    folders: {
      ...programs,
      '~/.claude/skills': {
        files: { 'notes/SKILL.md': skill('notes'), 'twice/SKILL.md': skill('twice', 'One way.'), 'odd/SKILL.md': 'no front matter\n' },
      },
      '~/.agents/skills': { files: { 'twice/SKILL.md': skill('twice', 'Another way.'), 'bare/SKILL.md': 'nor here\n' } },
      ledger: {
        git: 'committed',
        files: {
          '.mcp.json': JSON.stringify({ mcpServers: { own: { command: 'docs-mcp' } } }),
          '.claude/skills/house/SKILL.md': skill('house'),
        },
      },
    },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.ledger' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'ledger' },
      { call: 'CheckSetup', with: {}, command: 'setup' },
      { call: 'CheckSetup', with: {}, command: 'setup' },
      { call: 'GetAgentTools', with: { projectId: '$ledger.id' } },
      { call: 'SetToolSync', with: { kind: 'skill', on: true, takeBack: false }, command: 'on' },
      { call: 'SetToolKeptOut', with: { kind: 'skill', agent: 'codex', name: 'notes', out: true } },
      { call: 'SetToolKeptOut', with: { kind: 'skill', agent: 'codex', name: 'notes', out: false }, as: 'device' },
      { call: 'PickToolWay', with: { kind: 'skill', name: 'twice', way: 'apart' } },
      { call: 'SetToolRoles', with: { kind: 'skill', name: 'notes', roles: ['lead'], projectId: null }, command: 'lead' },
      { call: 'SetToolRoles', with: { kind: 'skill', name: 'notes', roles: ['lead'], projectId: null }, command: 'lead' },
      { call: 'SetToolRoles', with: { kind: 'skill', name: 'house', roles: ['reviewer'], projectId: null, repository: '$ledger.id' } },
      // A repository's own server is never run before the person turns it on.
      { call: 'GetServerDetail', with: { name: 'own', repository: '$ledger.id' } },
      { call: 'SetToolRoles', with: { kind: 'server', name: 'own', roles: ['lead'], projectId: null, repository: '$ledger.id' } },
      { call: 'GetServerDetail', with: { name: 'own', repository: '$ledger.id' } },
      { call: 'GetServerDetail', with: { name: 'missing', repository: '$ledger.id' }, refused: true },
      { call: 'GetAgentTools', with: { projectId: '$ledger.id' } },
      // What each agent would have for a message, before it starts: none held from its role, and none of the repository's for a coordinator.
      { call: 'GetCoordinator', with: { projectId: '$ledger.id', limit: 0 }, keep: 'coordinator' },
      ...agents.map((agentId) => listed('$coordinator.threadId', agentId)),
      { call: 'CreateTask', with: { projectId: '$ledger.id', title: 'Round it' }, keep: 'task' },
      ...agents.map((agentId) => listed('$task.threadId', agentId)),
      { call: 'SetToolRoles', with: { kind: 'skill', name: 'house', roles: ['lead'], projectId: null, repository: '$ledger.id' } },
      listed('$task.threadId', 'claude-code'),
      listed('$task.threadId', 'no-such-agent'),
      listed('thr_missing', 'codex'),
      { call: 'SetToolSync', with: { kind: 'skill', on: false, takeBack: true } },
      shown,
    ],
  },
  {
    name: 'a store with no skill of the person’s, and what it refuses',
    seed: 'opened',
    steps: [
      { call: 'ListSkills', with: {} },
      { call: 'CheckSkillUpdates', with: {} },
      { call: 'FindSkills', with: { source: 'not a repository' }, refused: true },
      { call: 'FindSkills', with: { source: 'https://elsewhere.example/someone/skills' }, refused: true },
      { call: 'StageSkill', with: { repo: 'not a repository', ref: 'main', subpath: 'a' }, refused: true },
      {
        call: 'ApproveSkill',
        with: {
          id: 'alpha',
          repo: 'someone/skills',
          ref: 'main',
          sha: 'a'.repeat(40),
          subpath: 'skills/alpha',
          treeHash: `sha256:${'0'.repeat(64)}`,
        },
        refused: true,
      },
      { call: 'RollBackSkill', with: { id: 'missing' }, refused: true },
      { call: 'UninstallSkill', with: { id: 'missing' }, command: 'gone' },
      { call: 'UninstallSkill', with: { id: 'missing' }, command: 'gone' },
      { call: 'ListSkills', with: {} },
    ],
  },
]
