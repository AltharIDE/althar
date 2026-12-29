import { mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { vectors } from '@althar/testing/vectors'
import { assert, describe, it, vi } from 'vitest'

import * as agentServers from '../../src/servers/agentServers'
import * as keepers from '../../src/servers/serverKeepers'
import { CLAUDE_TOOL_HOOK_EVENTS, CLAUDE_TOOL_NAMES, tomlProblem } from '../../src/servers/setupNames'
import { skillsFoundIn, skillsIn } from '../../src/servers/skills'
import { laidOut, ROOT, type Tree } from './stagedTree'

/*
 * The person's own MCP servers and skills as each of their agents keeps them, for the Rust to read, write and show the
 * same (apps/runtime/crates/agents/tests/agents/vectors/servers.rs). What these modules' own tests ask is heard as they
 * run here too, so a case added there is one here; beside them stand servers set up every way there is, files that say
 * more, less or nothing, and lists cut and mixed.
 */

const FILE = new URL('../../../../apps/runtime/crates/agents/tests/vectors/servers.json', import.meta.url)
const NAMES = fileURLToPath(new URL('../../../../apps/runtime/crates/agents/src/servers/claudeNames.json', import.meta.url))

const { asked, heardOf, READS, LISTS } = vi.hoisted(() => {
  const READS = ['parseJsonc', 'claudeServersIn', 'codexServersIn', 'openCodeServersIn', 'referenceOf', 'runsOf', 'sameServer', 'asWritten']
  const LISTS = ['parseClaudeList', 'parseCodexJson', 'parseCodexTable', 'parseOpenCodeList']
  const asked: Array<{ readonly what: string; readonly args: ReadonlyArray<unknown> }> = []
  /** A module whose functions of these names say what they are asked. */
  const heardOf = <M extends object>(actual: M, names: ReadonlyArray<string>): M =>
    Object.fromEntries(
      Object.entries(actual).map(([name, own]) => [
        name,
        !names.includes(name)
          ? own
          : (...args: ReadonlyArray<unknown>) => {
              asked.push({ what: name, args: JSON.parse(JSON.stringify(args)) as ReadonlyArray<unknown> })
              return (own as (...args: ReadonlyArray<unknown>) => unknown)(...args)
            },
      ]),
    ) as M
  return { asked, heardOf, READS, LISTS }
})

vi.mock('../../src/servers/agentServers', async (actual) => heardOf(await actual(), READS))
vi.mock('../../src/servers/serverKeepers', async (actual) => heardOf(await actual(), LISTS))

await import('../servers/agentServers.test')
await import('../servers/serverLists.test')

const REFERENCES = [
  '${A_1}',
  '{env:A_1}',
  '$A_1',
  '$1A',
  '${}',
  '${A}x',
  'a word',
  '',
  'Bearer ${A}',
  'bearer  {env:A}',
  'Bearer $A',
  'Bearer a word',
  'Bearer ${A}\nmore',
  'Bearer ',
  '${A}\n',
  'BEARER\t$é',
]
const SPECS: ReadonlyArray<agentServers.ServerSpec> = [
  { name: 'bare', transport: 'stdio' },
  {
    name: 'my "own"',
    transport: 'stdio',
    command: 'npx',
    args: ['-y', 'x\ty', 'é\u2028'],
    env: { MODE: '$MODE', '2': 'two', '1': '{env:ONE}' },
  },
  { name: 'none', transport: 'stdio', command: ' ', args: [], env: {} },
  { name: 'off', transport: 'stdio', command: 'tool', off: true, tokenVariable: 'ODD' },
  { name: 'a-b_9', transport: 'http' },
  { name: 'é', transport: 'sse', url: 'https://c.example/sse', off: true },
  {
    name: 'both',
    transport: 'http',
    url: 'https://b.example',
    headers: { Authorization: 'Bearer ${A}', 'X-Team': 'web' },
    tokenVariable: 'B',
  },
  { name: 'none', transport: 'http', url: 'https://b.example', headers: {}, off: true },
  ...REFERENCES.flatMap((value, at): ReadonlyArray<agentServers.ServerSpec> => [
    { name: `r${at}`, transport: 'http', url: 'u', headers: { Authorization: value } },
    { name: `l${at}`, transport: 'http', url: 'u', headers: { 'X-K': '1', authorization: value } },
    { name: `o${at}`, transport: 'sse', url: 'u', headers: { 'X-K': value } },
    { name: `e${at}`, transport: 'stdio', command: 'c', env: { K: value } },
  ]),
]

/** Pieces of what the agents' lists are made of, and what isn't theirs, put together in every order a seed gives. */
const PIECES = [
  'github',
  'plugin:x:github',
  'plugin:',
  ': ',
  ' - ',
  '  ',
  '\t',
  '\u00a0',
  '✓ Connected',
  '✘ Failed to connect',
  ' — ',
  ' – ',
  '⚠ Needs authentication',
  'needs_auth',
  '⏸ Pending',
  'connectedly',
  'failed: why',
  'FAILED',
  'Name  Command  Auth',
  'Name',
  '  Auth  ',
  'Not logged in',
  'o auth',
  'Unsupported',
  'No MCP servers configured',
  '●  ',
  '│   ',
  '└  ',
  '✓ ',
  '✗ ',
  '○ ',
  '\u001b[32m',
  '\u001b]0;title\u0007',
  '\u001b]8;;x\u001b\\',
  '\u001bM',
  '\r',
  '𝒳é',
]

const seeded = (seed: number) => {
  let state = seed
  return (below: number) => {
    state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0
    return Math.floor((state / 2 ** 32) * below)
  }
}

const NOT_JSON = [
  '',
  '{',
  '{"a":1}//',
  '/* a */{"a":/**/[1,2,/*b*/],}',
  '{"a":"// \\" /* ","b":"\\\\",}//x\n',
  '{"a":1 /* never ends',
  '{"a":"never ends',
  '[1,,2]',
  '[,]',
  '{"a":1,\u00a0}',
  '1/**/2',
  '/',
  '"a',
  '"\\',
  '{"b":[1.0,2e1],"2":1,"1":0}',
  '\ufeff{}',
]

const TOMLS = [
  '',
  'model = "o3"\n[features]\nweb = true\n',
  'a = 1\nb = = 2\n',
  '[features\n',
  'a = 1\na = 2\n',
  '[a]\n[a]\n',
  '[a.b]\n[a]\nc = 1\n',
  'a.b = 1\n[a]\nc = 1\n',
  'a = { b = 1, c = 2, }\n',
  'a = {\n b = 1\n}\n',
  "a = 'x'\nb = '''\ny'''\nc = \"\"\"z\\\n  z\"\"\"\n",
  'a = "\\q"\n',
  'a = "\\x41\\e"\n',
  'a = 1979-05-27T07:32:00Z\nb = 07:32\n',
  'a = 1979-13-27\n',
  'a = 0x1F\nb = 1_000\nc = inf\nd = -nan\n',
  'a = 01\n',
  'a = 1__0\n',
  'a = [1, "two", [3]]\n',
  '[[a]]\nb = 1\n[[a]]\nb = 2\n',
  'a = "never ends\n',
  'a\n',
  '= 1\n',
  '\ufeffa = 1\n',
  'a = "\u0001"\n',
  '# only a note',
  'a = 1 # note\r\nb = 2\r\n',
  'a = 1\rb = 2\n',
  '"" = 1\n',
  'é = 1\n',
]

const HOMES: Readonly<Record<string, { readonly env?: Readonly<Record<string, string>>; readonly tree: Tree }>> = {
  'nothing there': { tree: {} },
  'each in its place': {
    tree: {
      'home/.claude.json': JSON.stringify({
        mcpServers: {
          b: { command: 'b' },
          '1': { type: 'sse', url: 'https://one.example' },
          a: { url: 'https://a.example', headers: { X: 1 } },
        },
        projects: {},
      }),
      'home/.codex/config.toml':
        'model = "x"\n[mcp_servers."a b"]\ncommand = "b"\nargs = ["1", "2"]\nenabled = false\n[mcp_servers."a b".env]\nK = "v"\n[mcp_servers.3]\nurl = "https://three.example"\nbearer_token_env_var = "T"\n[mcp_servers.bad]\nargs = [1]\ncommand = 3\n',
      'home/.config/opencode/config.json': '{"mcp":{"a":{"command":["a","b"],"enabled":true},"z":{"type":"remote","command":["c"]}}}',
      'home/.config/opencode/opencode.jsonc': '{ // note\n "mcp": { "c": { "command": ["c"], }, }, }',
    },
  },
  'moved elsewhere': {
    env: { CLAUDE_CONFIG_DIR: '<root>/c/', CODEX_HOME: '<root>/home/x', XDG_CONFIG_HOME: '<root>/xdg' },
    tree: {
      'c/.claude.json': '{"mcpServers":{"moved":{"command":"m"}}}',
      'home/x/config.toml': '[mcp_servers.moved]\ncommand = "m"\n',
      'xdg/opencode/config.json': '{"mcp":{"moved":{"command":["m"]}}}',
    },
  },
  'moved to nothing': {
    env: { CLAUDE_CONFIG_DIR: '', CODEX_HOME: '', XDG_CONFIG_HOME: '' },
    tree: { 'home/.claude.json': '{"mcpServers":[]}', 'home/.config/opencode/opencode.json': 'null' },
  },
  'none can be read': {
    tree: { 'home/.claude.json': '{ nope', 'home/.codex/config.toml': 'a = = 1', 'home/.config/opencode/opencode.json': '{ oops' },
  },
  'comments where none are taken': {
    tree: { 'home/.claude.json': '{} // a note', 'home/.codex/config.toml': '', 'home/.config/opencode/opencode.json': '' },
  },
  'not what they say they are': {
    tree: {
      'home/.claude.json': { folder: true },
      'home/.codex/config.toml': { link: '<root>/nowhere' },
      'home/.config/opencode/opencode.jsonc': { link: '<root>/nowhere' },
      'home/.config/opencode/opencode.json': { link: '<root>/kept.json' },
      'kept.json': '{"mcp":{"linked":{"command":["l"]}}}',
    },
  },
  'bytes that are no text': {
    tree: { 'home/.claude.json': { bytes: Buffer.from('{"mcpServers":{"\xff":{"command":"c"}}}', 'latin1').toString('base64') } },
  },
}

const REPOSITORIES: Readonly<Record<string, Tree>> = {
  nothing: {},
  broken: { '.mcp.json': '{ nope' },
  one: { '.mcp.json': '{"mcpServers":{"r":{"url":"https://r.example"},"s":{"command":"s","args":["a",1]}}}' },
}

const SKILLS: Tree = {
  'one/b/SKILL.md': '---\nname: its-name\ndescription: "What it does: more"\n---\nWords',
  'one/a/SKILL.md': "---\r\ndescription: ''\r\nname: 'plain'\r\n---\r\n",
  // Before `b` in the order of bytes, and a folder of its own on a Mac's disk too.
  'one/B2/SKILL.md': '---\nname: its-name\ndescription: a second of the name\n---\n',
  'one/none/SKILL.md': '---\ndescription: no name\n---\nname: late',
  'one/words/SKILL.md': 'name: nothing around it',
  'one/spaced/SKILL.md': '---\n name: indented\nname:\u00a0spaced\u2028name: not\n---\n',
  'one/quote/SKILL.md': '---\nname: "\'mixed\'"\ndescription: "\n---\n',
  'one/open/SKILL.md': '---\nname: open\n',
  'one/a-file.md': 'not a skill',
  'one/folder/SKILL.md': { folder: true },
  'one/late/SKILL.md': `---\ndescription: ${'x'.repeat(70_000)}\nname: late\n---\n`,
  'one/linked': { link: '<root>/kept' },
  'one/lost/SKILL.md': { link: '<root>/nowhere' },
  'one/bytes/SKILL.md': { bytes: Buffer.from('---\nname: a\xffb\n---\n', 'latin1').toString('base64') },
  'kept/SKILL.md': '---\nname: kept\n---\n',
  'two/b/SKILL.md': '---\nname: plain\ndescription: in the second folder\n---\n',
  'two/c/SKILL.md': '---\nname: 0\n---more',
}

describe('the person’s servers and skills, for the Rust', () => {
  const heard = <T>(found: ReadonlyMap<string, T> | undefined) => (found === undefined ? null : [...found])
  const answers: Readonly<Record<string, (...args: Array<never>) => unknown>> = {
    parseJsonc: (text) => JSON.stringify(agentServers.parseJsonc(text)) ?? null,
    claudeServersIn: agentServers.claudeServersIn,
    codexServersIn: agentServers.codexServersIn,
    openCodeServersIn: agentServers.openCodeServersIn,
    referenceOf: (value) => agentServers.referenceOf(value) ?? null,
    runsOf: agentServers.runsOf,
    sameServer: agentServers.sameServer,
    asWritten: agentServers.asWritten,
    parseClaudeList: (output) => heard(keepers.parseClaudeList(output)),
    parseCodexJson: (output) => heard(keepers.parseCodexJson(output)),
    parseCodexTable: (output) => heard(keepers.parseCodexTable(output)),
    parseOpenCodeList: (output) => heard(keepers.parseOpenCodeList(output)),
    readsToml: (text) => tomlProblem(text) === undefined,
  }

  it.skipIf(process.platform === 'win32')('are read, written and shown the same', () => {
    const { vector, kept } = vectors(FILE)
    const cases = new Map<string, { readonly what: string; readonly args: ReadonlyArray<unknown> }>()
    const ask = (what: string, ...args: ReadonlyArray<unknown>) => cases.set(JSON.stringify([what, args]), { what, args })
    for (const one of asked) ask(one.what, ...one.args)
    for (const text of NOT_JSON) ask('parseJsonc', text)
    for (const text of TOMLS) ask('readsToml', text)
    for (const config of [
      null,
      [],
      'a',
      { mcpServers: null, mcp_servers: [], mcp: 1 },
      { mcpServers: { a: { command: '', args: [], env: {}, url: 1 } } },
    ])
      for (const what of ['claudeServersIn', 'codexServersIn', 'openCodeServersIn']) ask(what, config)
    for (const value of REFERENCES) ask('referenceOf', value)
    for (const spec of SPECS) {
      ask('runsOf', spec)
      for (const other of SPECS.filter(({ name }) => name.slice(1) === spec.name.slice(1)))
        ask('sameServer', spec, { ...other, name: spec.name })
      ask('asWritten', spec, { ...spec, off: true })
    }
    const below = seeded(20_261_228)
    for (let at = 0; at < 400; at += 1) {
      const lines = Array.from({ length: 1 + below(5) }, () =>
        Array.from({ length: 1 + below(6) }, () => PIECES[below(PIECES.length)]).join(''),
      )
      const output = lines.join('\n')
      ask(LISTS[at % 4] ?? '', output)
    }
    let at = 0
    for (const { what, args } of cases.values())
      vector(`${what} ${(at += 1)}`, { what, args }, answers[what]?.(...(args as Array<never>)) ?? null)

    for (const spec of SPECS)
      for (const agent of agentServers.SYNCED_AGENTS) {
        const { keeps, cant, writes, lines } = keepers.keeperOf(agent)
        vector(
          `${agent} keeps ${JSON.stringify(spec)}`,
          { what: 'keeps', agent, spec },
          {
            ...(keeps.kind === 'command' ? { add: keeps.add(spec) } : { entry: JSON.stringify(keeps.entry(spec)) }),
            cant: cant?.(spec) ?? null,
            writes: writes?.(spec) ?? null,
            lines: lines(spec),
          },
        )
      }
    for (const agent of agentServers.SYNCED_AGENTS) {
      const { name, program, agent: id, file, keeps, list, skills } = keepers.keeperOf(agent)
      const refused = ["error: unexpected argument '--json' found", 'Unknown Option', 'error: not logged in']
      vector(
        `${agent}’s keeper`,
        { what: 'keeper', agent, refused },
        {
          name,
          program,
          agent: id,
          file,
          keeps: keeps.kind === 'command' ? [keeps.remove('a b'), keeps.login('a b')] : [keeps.under, keeps.fresh],
          asks: list.asks.map(({ args }) => args),
          older: refused.map((said) => list.older?.test(said) ?? false),
          skills: {
            named: skills.named,
            alsoReads: skills.alsoReads,
            plugins: skills.plugins,
            repository: skills.repository,
            at: [{}, { XDG_CONFIG_HOME: '/x' }, { XDG_CONFIG_HOME: '' }].map((env) => skills.at('/home', env)),
          },
        },
      )
    }

    const staged = <A>(tree: Tree, of: (root: string) => A): unknown => {
      const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-staged-')))
      try {
        laidOut(root, tree)
        return JSON.parse(JSON.stringify(of(root)).replaceAll(root, ROOT))
      } finally {
        rmSync(root, { recursive: true, force: true })
      }
    }
    for (const [name, { tree, env = {} }] of Object.entries(HOMES))
      vector(
        `homes, ${name}`,
        { what: 'homes', tree, env },
        staged(tree, (root) => {
          const placed = Object.fromEntries(Object.entries(env).map(([key, value]) => [key, value.replaceAll(ROOT, root)]))
          return agentServers.SYNCED_AGENTS.map((agent) => agentServers.agentServers(agent, { homeDir: join(root, 'home'), env: placed }))
        }),
      )
    for (const [name, tree] of Object.entries(REPOSITORIES))
      vector(`a repository, ${name}`, { what: 'repository', tree }, staged(tree, agentServers.repositoryServers))
    vector(
      'skills found',
      { what: 'skills', tree: SKILLS, folders: ['one', 'nowhere', 'two', 'one/a-file.md'] },
      staged(SKILLS, (root) => {
        const folders = ['one', 'nowhere', 'two', 'one/a-file.md'].map((folder) => join(root, folder))
        return { seen: skillsIn(folders), said: skillsFoundIn(folders), dollar: skillsFoundIn(folders, '$') }
      }),
    )
    kept()
  })

  it('has Claude Code’s names as the Rust reads them', () => {
    const now = `${JSON.stringify({ tools: CLAUDE_TOOL_NAMES, toolHookEvents: CLAUDE_TOOL_HOOK_EVENTS }, null, 2)}\n`
    if (process.env.ALTHAR_WRITE_VECTORS === '1') writeFileSync(NAMES, now)
    assert.strictEqual(readFileSync(NAMES, 'utf8'), now, 'claudeNames.json isn’t what the TypeScript has: ALTHAR_WRITE_VECTORS=1')
  })
})
