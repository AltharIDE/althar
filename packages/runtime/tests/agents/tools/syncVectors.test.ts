import { mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, relative } from 'node:path'

import type { SyncedAgent } from '@althar/provider-adapters'
import { removeTreeSync } from '@althar/testing'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from 'vitest'

import * as health from '../../../src/agents/tools/mcpHealth'
import * as sync from '../../../src/agents/tools/mcpSync'
import * as skills from '../../../src/agents/tools/skillSync'
import { addServer, removeServer, type ServerRefused } from '../../../src/coordinator/tools/mcpAdd'
import { fakeAgents, GITHUB_NPX, stringify } from '../../support/agentHome'

/*
 * The person's servers and skills kept the same in each of their agents, for the Rust to do the same (apps/runtime/crates/
 * place/tests/agents/tool_sync.rs): a home, what is done in it step by step, and after each step what it gave, which files
 * changed and how, what Althar keeps, and what it would do next. What each agent's own command answered, and what it left in
 * its files, is told with the step, as the Rust has no fake of its own to write them. Every value made up.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/tool-sync.json', import.meta.url))

type Files = Readonly<Record<string, string | null>>
type Way = SyncedAgent | 'apart'
type Step =
  | { readonly do: 'on' | 'reconcile' | 'check' | 'skillsOn' | 'skillsReconcile' }
  | { readonly do: 'off' | 'skillsOff'; readonly takeBack: boolean }
  | { readonly do: 'keepOut' | 'putBack' | 'signIn' | 'keepSkillOut' | 'putSkillBack'; readonly agent: SyncedAgent; readonly name: string }
  | { readonly do: 'pick' | 'pickSkill'; readonly name: string; readonly way: Way }
  | { readonly do: 'undo'; readonly line: number }
  | {
      readonly do: 'note'
      readonly agent: SyncedAgent
      readonly name: string
      readonly status: 'connected' | 'needs-auth' | 'failed' | 'pending' | 'disabled'
      readonly why?: string
    }
  | { readonly do: 'add'; readonly server: Parameters<typeof addServer>[1]; readonly agents: ReadonlyArray<SyncedAgent> }
  | { readonly do: 'remove'; readonly name: string }
  /** The person writes a file, links it (`-> path`), or takes it out (null). */
  | { readonly do: 'write'; readonly files: Files }
  /** Althar is started with these variables. */
  | { readonly do: 'env'; readonly env: Readonly<Record<string, string>> }
  /** This much time goes by. */
  | { readonly do: 'later'; readonly hours: number }

type Answers = Readonly<Record<string, { readonly code: number; readonly output: string }>>
interface Given {
  readonly files?: Files
  readonly steps: ReadonlyArray<Step>
  /** The programs that can't write their settings, by step. */
  readonly fails?: Readonly<Record<number, ReadonlyArray<string>>>
  /** What a command answers instead of the fake's own, by its line or its program. */
  readonly answers?: Answers
}

const PROFILE = 'profile'
const CLAUDE = '.claude.json'
const CODEX = '.codex/config.toml'
const OPENCODE = '.config/opencode/opencode.json'
const claude = (servers: Record<string, unknown>, rest = {}) => ({ [CLAUDE]: JSON.stringify({ ...rest, mcpServers: servers }, null, 2) })
const codex = (servers: Record<string, unknown>, rest = {}) => ({ [CODEX]: stringify({ ...rest, mcp_servers: servers }) })
const opencode = (servers: Record<string, unknown>) => ({ [OPENCODE]: JSON.stringify({ mcp: servers }, null, 2) })
const http = (url: string, more = {}) => ({ type: 'http', url, ...more })
const skill = (at: string, name: string, body = `---\nname: ${name}\n---\n${name}\n`) => ({ [`${at}/${name}/SKILL.md`]: body })
const IN = { claude: '.claude/skills', codex: '.agents/skills', opencode: '.config/opencode/skills' }

const put = (home: string, files: Files) => {
  for (const [path, holds] of Object.entries(files)) {
    const at = join(home, path)
    if (holds === null || holds.startsWith('-> ')) rmSync(at, { force: true })
    if (holds === null) continue
    mkdirSync(dirname(at), { recursive: true })
    if (holds.startsWith('-> ')) symlinkSync(join(home, holds.slice(3)), at, 'dir')
    else writeFileSync(at, holds.replaceAll('$HOME', home))
  }
}

/** Every file in a folder, by its path; a link as where it goes. */
const treeOf = (home: string) => {
  const tree: Record<string, string> = {}
  const walk = (folder: string) => {
    for (const entry of readdirSync(folder, { withFileTypes: true })) {
      const at = join(folder, entry.name)
      const path = relative(home, at)
      if (entry.isSymbolicLink()) tree[path] = `-> ${readlinkSync(at).replaceAll(home, '$HOME')}`
      else if (entry.isDirectory()) walk(at)
      else tree[path] = readFileSync(at, 'utf8')
    }
  }
  walk(home)
  return tree
}

const RECORDS = ['mcp-sync.json', 'mcp-health.json', 'skill-sync.json'].map((name) => `${PROFILE}/${name}`)

const play = async ({ files = {}, steps, fails = {}, answers = {} }: Given) => {
  const home = realpathSync(mkdtempSync(join(tmpdir(), 'althar-tool-vectors-')))
  try {
    put(home, files)
    let millis = Date.parse('2026-11-07T10:00:00.000Z')
    const played: Array<{ step: Step; ran: ReadonlyArray<unknown>; at: string }> = []
    const came: Array<unknown> = []
    let before = treeOf(home)
    let env: Readonly<Record<string, string>> = {}
    for (const [index, step] of steps.entries()) {
      millis += 1000
      const fake = fakeAgents(home, fails[index])
      const ran: Array<unknown> = []
      const text = (path: string) => treeOf(home)[path] ?? null
      const io = {
        ...fake.io,
        folder: join(home, PROFILE),
        homeDir: home,
        env,
        home: { homeDir: home, env },
        now: () => new Date(millis).toISOString(),
        run: async (command: string, args: ReadonlyArray<string>) => {
          const line = [command, ...args].join(' ')
          const said = answers[line] ?? answers[command] ?? (await fake.io.run(command, args))
          ran.push({ line, ...said, leaves: { [CLAUDE]: text(CLAUDE), [CODEX]: text(CODEX) } })
          return said
        },
      }
      const errors = async (step: Promise<{ readonly errors: ReadonlyArray<string> }>) => (await step).errors
      const doing = async (): Promise<unknown> => {
        switch (step.do) {
          case 'on':
            return errors(sync.turnOn(io))
          case 'reconcile':
            return errors(sync.reconcile(io))
          case 'off':
            return errors(sync.turnOff(io, step.takeBack))
          case 'keepOut':
            return await sync.keepOut(io, step.agent, step.name)
          case 'putBack':
            return void (await sync.putBack(io, step.agent, step.name))
          case 'pick':
            return void (await sync.pickWay(io, step.name, step.way))
          case 'undo':
            return await sync.undoSince(io, sync.readRecord(io).since[step.line]?.id ?? 'no such line')
          case 'signIn':
            return sync.signIn(io, step.agent, step.name)
          case 'check':
            return void (await health.checkHealth(io))
          case 'note':
            return health.noteServerStatus(io, step.agent, step.name, step.status, step.why)
          case 'add':
            return addServer(io, step.server, step.agents)
          case 'remove':
            return removeServer(io, step.name)
          case 'skillsOn':
            return void skills.turnSkillsOn(io)
          case 'skillsReconcile':
            return void skills.reconcileSkills(io)
          case 'skillsOff':
            return skills.turnSkillsOff(io, step.takeBack)
          case 'keepSkillOut':
            return skills.keepSkillOut(io, step.agent, step.name)
          case 'putSkillBack':
            return void skills.putSkillBack(io, step.agent, step.name)
          case 'pickSkill':
            return void skills.pickSkill(io, step.name, step.way)
          case 'write':
            return put(home, step.files)
          case 'env':
            env = Object.fromEntries(Object.entries(step.env).map(([key, value]) => [key, value.replaceAll('$HOME', home)]))
            return undefined
          case 'later':
            millis += step.hours * 60 * 60 * 1000
            return undefined
        }
      }
      const gives = await doing().catch((error: unknown) => {
        const { code, message } = error as ServerRefused
        if (code === undefined) return { failed: message }
        return { refused: code, ...(code.why === 'unchanged' ? { message } : {}) }
      })
      const after = treeOf(home)
      const changed = Object.fromEntries(
        [...new Set([...Object.keys(before), ...Object.keys(after)])]
          .filter((path) => before[path] !== after[path] && !RECORDS.includes(path))
          .map((path) => [path, after[path] ?? null]),
      )
      const records = Object.fromEntries(
        RECORDS.filter((path) => after[path] !== undefined).map((path) => {
          const text = after[path]!
          try {
            return [path, JSON.parse(text)]
          } catch {
            return [path, text]
          }
        }),
      )
      before = after
      played.push({ step, ran, at: io.now() })
      came.push({
        gives: gives ?? null,
        changed,
        records,
        servers: sync.syncState(io).plan,
        skills: skills.skillState(io).plan,
      })
    }
    const named = (value: unknown) => JSON.parse(JSON.stringify(value).replaceAll(home, '$HOME')) as unknown
    return { input: named({ files, steps: played }), output: named(came) }
  } finally {
    removeTreeSync(home)
  }
}

const LINEAR = http('https://mcp.linear.app/mcp')

/** What Althar keeps as it stops part-way: a write of `a` into Claude Code begun, over the person's own. */
const BEGAN = {
  agent: 'claude',
  spec: { name: 'a', transport: 'stdio', command: 'two' },
  at: '2026-11-07T09:00:00.000Z',
  before: {
    spec: { name: 'a', transport: 'stdio', command: 'one' },
    entry: '{"command":"one","timeout":7}',
    copy: '$HOME/profile/backups/claude-2026-11-07T09-00-00-000Z.json',
  },
}
const stopped = (record: object) => ({
  [`${PROFILE}/mcp-sync.json`]: JSON.stringify({
    on: true,
    picks: { a: 'opencode' },
    looked: true,
    keptOut: { claude: [], codex: ['a'], opencode: [] },
    seen: { claude: ['a'], codex: [], opencode: ['a'] },
    ...record,
  }),
})
const linking = (link: object) => ({
  [`${PROFILE}/skill-sync.json`]: JSON.stringify({
    on: true,
    picks: { notes: 'claude' },
    linked: [
      {
        agent: 'codex',
        name: 'notes',
        link: `$HOME/${IN.codex}/notes`,
        target: `$HOME/${IN.claude}/notes`,
        at: '2026-11-07T09:00:00.000Z',
        before: '$HOME/my-skills/notes',
        ...link,
      },
    ],
  }),
})
const CASES: Readonly<Record<string, Given>> = {
  'on, what each has is written in the others, their own settings and comments kept, and taken back out': {
    files: {
      ...claude({ linear: LINEAR }, { numStartups: 41 }),
      ...codex({ context7: { command: 'npx', args: ['-y', '@upstash/context7-mcp'] } }, { model: 'gpt-6.1' }),
      [OPENCODE]: '{\n  // the person’s own note\n  "theme": "system"\n}\n',
    },
    steps: [{ do: 'reconcile' }, { do: 'on' }, { do: 'reconcile' }, { do: 'off', takeBack: true }],
  },
  'one the person changed since is theirs, and stays as the rest are taken back': {
    files: claude({ linear: LINEAR, mine: { command: 'my-server' }, a: { command: 'a', env: { MODE: 'one' } } }),
    steps: [
      { do: 'on' },
      {
        do: 'write',
        files: codex({
          linear: { url: 'https://mcp.linear.app/mcp', enabled: false },
          mine: { command: 'my-server' },
          a: { command: 'a', env: { MODE: 'two' } },
        }),
      },
      { do: 'reconcile' },
      { do: 'off', takeBack: true },
    ],
  },
  'off with what it added left in, and on again': {
    files: claude({ mine: { command: 'my-server' } }),
    steps: [{ do: 'on' }, { do: 'off', takeBack: false }, { do: 'on' }, { do: 'off', takeBack: true }],
  },
  'one kept out of an agent, one the person took out, each put back': {
    files: claude({ a: { command: 'a' }, b: { command: 'b' } }),
    steps: [
      { do: 'on' },
      { do: 'keepOut', agent: 'codex', name: 'a' },
      { do: 'write', files: opencode({ a: { type: 'local', command: ['a'] } }) },
      { do: 'reconcile' },
      { do: 'putBack', agent: 'codex', name: 'a' },
      { do: 'undo', line: 0 },
      { do: 'undo', line: 0 },
      { do: 'undo', line: 7 },
    ],
  },
  'kept out before it is ever on': {
    files: claude({ a: { command: 'a' }, b: { command: 'b' } }),
    steps: [{ do: 'keepOut', agent: 'opencode', name: 'b' }, { do: 'on' }, { do: 'putBack', agent: 'opencode', name: 'b' }],
  },
  'one the person added since is copied, and the copy undone': {
    files: claude({ a: { command: 'a' } }),
    steps: [
      { do: 'on' },
      { do: 'write', files: claude({ a: { command: 'a' }, notion: http('https://mcp.notion.com/mcp') }) },
      { do: 'reconcile' },
      { do: 'signIn', agent: 'codex', name: 'notion' },
      { do: 'signIn', agent: 'opencode', name: 'notion' },
      { do: 'undo', line: 0 },
    ],
  },
  'a sign-in is one word to the shell, whatever its server is called': {
    steps: [
      { do: 'signIn', agent: 'claude', name: 'linear' },
      { do: 'signIn', agent: 'codex', name: 'a; touch b' },
      { do: 'signIn', agent: 'claude', name: "it's $(touch b)" },
    ],
  },
  'one set up two ways waits for the person’s pick, and one they change after it asks again': {
    files: {
      ...claude({ github: GITHUB_NPX }),
      ...codex({ github: { command: 'docker', args: ['run', '-i', 'ghcr.io/github/github-mcp-server'] } }),
    },
    steps: [
      { do: 'on' },
      { do: 'pick', name: 'github', way: 'codex' },
      { do: 'write', files: claude({ github: { command: 'my-github-mcp' } }) },
      { do: 'reconcile' },
      { do: 'pick', name: 'github', way: 'apart' },
      { do: 'reconcile' },
    ],
  },
  'one of the person’s written over is given back as it was, in its place in OpenCode’s file': {
    files: {
      ...claude({ a: { command: 'one' }, b: { command: 'b-one', timeout: 7 } }),
      [OPENCODE]:
        '{\n  "mcp": { // mine\n    "a": { "type": "local", /* two */ "command": ["two"] }, // here\n    "b": {"type":"local","command":["b-two"]},\n  },\n}\n',
    },
    steps: [
      { do: 'on' },
      { do: 'pick', name: 'a', way: 'claude' },
      { do: 'pick', name: 'b', way: 'opencode' },
      // Picked again, what is given back is still the person's.
      { do: 'write', files: { [CODEX]: '[mcp_servers.b]\ncommand = "b-three"\n' } },
      { do: 'pick', name: 'b', way: 'codex' },
      { do: 'off', takeBack: true },
    ],
  },
  'one of the person’s that Codex’s command can’t write whole stays written over, and is said': {
    files: { ...claude({ a: { command: 'one' } }), ...codex({ a: { command: 'two', startup_timeout_sec: 30 } }) },
    steps: [
      { do: 'on' },
      { do: 'pick', name: 'a', way: 'claude' },
      { do: 'keepOut', agent: 'codex', name: 'a' },
      { do: 'off', takeBack: true },
    ],
  },
  'one of the person’s that couldn’t be given back leaves what was written over it': {
    files: { ...claude({ a: { command: 'one' } }), ...opencode({ a: { type: 'local', command: ['two'] } }) },
    answers: { 'claude mcp add-json --scope user a {"command":"one"}': { code: 1, output: 'claude can’t write' } },
    steps: [{ do: 'on' }, { do: 'pick', name: 'a', way: 'opencode' }, { do: 'off', takeBack: true }, { do: 'on' }],
  },
  'what an agent’s command says as it fails is kept without the values it was given': {
    files: opencode({
      a: { type: 'local', command: ['a', '{'], environment: { KEY: 'made-up-for-a-test', N: '1' } },
      b: { type: 'remote', url: 'https://b.example/mcp', headers: { 'X-Team': 'blue web' } },
    }),
    answers: {
      'claude mcp add-json --scope user a {"type":"stdio","command":"a","args":["{"],"env":{"KEY":"made-up-for-a-test","N":"1"}}': {
        code: 1,
        output: 'trying\nno: KEY=made-up-for-a-test, N=1',
      },
      'claude mcp add-json --scope user b {"type":"http","url":"https://b.example/mcp","headers":{"X-Team":"blue web"}}': {
        code: 1,
        output: 'no blue web, and web alone, not webs',
      },
      'codex mcp add a --env KEY=made-up-for-a-test --env N=1 -- a {': { code: 1, output: 'made-up-for-a-test?' },
    },
    steps: [{ do: 'on' }],
  },
  'what the person takes out that was written over their own is kept out, and where their own is, is said': {
    files: { ...claude({ a: { command: 'one' }, z: { command: 'z' } }), ...opencode({ a: { type: 'local', command: ['two'] } }) },
    steps: [
      { do: 'on' },
      { do: 'pick', name: 'a', way: 'opencode' },
      { do: 'write', files: claude({ z: { command: 'z' } }) },
      { do: 'reconcile' },
      { do: 'reconcile' },
      { do: 'putBack', agent: 'claude', name: 'a' },
      { do: 'write', files: claude({ z: { command: 'z' } }) },
      { do: 'off', takeBack: true },
      { do: 'off', takeBack: true },
    ],
  },
  'a file that has gone, or has nothing in it, takes nothing out until one that reads does': {
    files: { ...claude({ a: { command: 'a' }, b: { command: 'b' } }), ...opencode({ c: { type: 'local', command: ['c'] } }) },
    steps: [
      { do: 'on' },
      { do: 'write', files: { [CLAUDE]: null, [CODEX]: '' } },
      { do: 'reconcile' },
      { do: 'off', takeBack: true },
      { do: 'on' },
      { do: 'write', files: { ...claude({ a: { command: 'a' }, c: { command: 'c' } }), [CODEX]: 'model = "o3"\n' } },
      { do: 'reconcile' },
    ],
  },
  'what was seen in one of Codex’s homes says nothing of another': {
    files: {
      ...claude({ a: { command: 'a' } }),
      'other/config.toml': '[mcp_servers.a]\ncommand = "a"\n[mcp_servers.x]\ncommand = "x"\n',
      ...opencode({}),
    },
    steps: [
      { do: 'on' },
      { do: 'env', env: { CODEX_HOME: '$HOME/other' } },
      { do: 'reconcile' },
      { do: 'env', env: {} },
      { do: 'reconcile' },
      { do: 'off', takeBack: true },
    ],
  },
  'what was written in OpenCode’s file is still Althar’s once the person renames it': {
    files: { ...claude({ a: { command: 'a' }, b: { command: 'b' } }), [OPENCODE]: '{}' },
    steps: [
      { do: 'on' },
      {
        do: 'write',
        files: {
          [OPENCODE]: null,
          [`${OPENCODE}c`]: '{"mcp":{"a":{"type":"local","command":["a"]},"b":{"type":"local","command":["b"],"enabled":false}}}',
        },
      },
      { do: 'reconcile' },
      { do: 'off', takeBack: true },
    ],
  },
  'a write Althar stopped in the middle of is given back, never taken for one the person took out': {
    files: { ...claude({ z: { command: 'z' } }), ...opencode({ a: { type: 'local', command: ['two'] } }), ...stopped({ began: [BEGAN] }) },
    steps: [{ do: 'reconcile' }, { do: 'off', takeBack: true }],
  },
  'a write Althar stopped in the middle of is given back where the switch is off, and tried again where it can’t be': {
    files: {
      ...claude({ z: { command: 'z' } }),
      ...opencode({ a: { type: 'local', command: ['two'] } }),
      ...stopped({ began: [BEGAN], on: false }),
    },
    fails: { 0: ['claude'], 1: ['claude'] },
    steps: [{ do: 'reconcile' }, { do: 'on' }, { do: 'reconcile' }],
  },
  'one Althar wrote as it stopped is its own to take back': {
    files: {
      ...claude({ a: { command: 'two' } }),
      ...opencode({ a: { type: 'local', command: ['two'] } }),
      ...stopped({ began: [BEGAN] }),
    },
    steps: [{ do: 'reconcile' }, { do: 'off', takeBack: true }],
  },
  'one Althar was taking back as it stopped is given back, or still its own': {
    files: {
      ...claude({ z: { command: 'z' } }),
      ...opencode({ a: { type: 'local', command: ['two'] } }),
      ...stopped({
        began: [
          {
            ...BEGAN,
            was: { agent: 'claude', spec: { name: 'a', transport: 'stdio', command: 'zero' }, at: BEGAN.at, before: BEGAN.before },
          },
        ],
      }),
    },
    steps: [{ do: 'reconcile' }, { do: 'keepOut', agent: 'claude', name: 'a' }],
  },
  'one of the person’s is put back where the one they picked couldn’t be written over it': {
    files: {
      ...claude({
        a: { command: 'one', timeout: 7 },
        b: { command: 'b-one' },
        c: { command: 'c-one' },
        d: { type: 'sse', url: 'https://d.example/sse' },
      }),
      ...codex({
        b: { command: 'b-two', args: ['x y'], env: { MODE: 'one' } },
        c: { command: 'c-two', startup_timeout_sec: 30 },
        d: { url: 'https://d.example/mcp', http_headers: { 'X-Team': 'web' } },
      }),
      ...opencode({ a: { type: 'local', command: ['two'] }, z: { type: 'local', command: ['z'] } }),
    },
    answers: {
      'claude mcp add-json --scope user a {"type":"stdio","command":"two","args":[]}': { code: 1, output: 'claude can’t write' },
      'codex mcp add b -- b-one': { code: 1, output: 'codex can’t write' },
      'codex mcp add c -- c-one': { code: 1, output: 'codex can’t write' },
    },
    steps: [
      { do: 'on' },
      { do: 'pick', name: 'a', way: 'opencode' },
      { do: 'pick', name: 'b', way: 'claude' },
      { do: 'pick', name: 'c', way: 'claude' },
      { do: 'reconcile' },
      { do: 'reconcile' },
    ],
  },
  'one picked in OpenCode’s place is written where the person’s was': {
    files: {
      ...claude({ a: { command: 'one' } }),
      [OPENCODE]:
        '{\n  "mcp": { // mine\n    "a": { "type": "local", /* two */ "command": ["two"] }, // here\n    "z": {"type":"local","command":["z"]},\n  },\n}\n',
    },
    steps: [{ do: 'on' }, { do: 'pick', name: 'a', way: 'claude' }],
  },
  'a secret written out is copied nowhere, by a pick neither, and a token goes by its variable': {
    files: {
      ...claude({
        plain: { command: 'srv', env: { API_TOKEN: 'made-up-for-a-test' } },
        named: http('https://api.example.com/mcp', { headers: { Authorization: 'Bearer ${EXAMPLE_TOKEN}' } }),
        tool: { command: 'tool', env: { API_TOKEN: 'made-up-for-a-test' } },
      }),
      ...codex({ tool: { command: 'tool-other' } }),
    },
    steps: [{ do: 'on' }, { do: 'pick', name: 'tool', way: 'claude' }],
  },
  'what an agent can’t be given': {
    files: claude({
      events: { type: 'sse', url: 'https://events.example/sse' },
      team: http('https://team.example/mcp', { headers: { 'X-Team': 'web' } }),
      written: http('https://written.example/mcp', { headers: { Authorization: 'Bearer made-up' } }),
      named: { command: 'named', env: { HOME_DIR: '${HOME}' } },
      fine: { command: 'fine', args: ['--mode', 'one two'], env: { MODE: 'one' } },
    }),
    steps: [{ do: 'on' }],
  },
  'a token written each agent’s way is one set-up': {
    files: {
      ...claude({
        api: http('https://api.example/mcp', { headers: { Authorization: 'Bearer ${ONE}' } }),
        two: http('https://two.example/mcp', { headers: { Authorization: 'Bearer ${ONE}' } }),
      }),
      ...codex({
        api: { url: 'https://api.example/mcp', bearer_token_env_var: 'ONE' },
        two: { url: 'https://two.example/mcp', bearer_token_env_var: 'TWO' },
      }),
    },
    steps: [{ do: 'on' }],
  },
  'one an agent has turned off': {
    files: {
      ...claude({ a: { command: 'a' }, b: { command: 'b' } }),
      ...codex({ a: { command: 'a', enabled: false }, b: { command: 'other', enabled: false } }),
      ...opencode({ c: { type: 'remote', url: 'https://c.example/mcp', enabled: false } }),
    },
    steps: [{ do: 'on' }, { do: 'pick', name: 'b', way: 'claude' }],
  },
  'a file it can’t read is left alone': {
    files: { ...claude({ a: { command: 'a' } }), [OPENCODE]: '{ "mcp": { oops', [CODEX]: 'model = "gpt"\nmcp_servers = [\n' },
    steps: [{ do: 'on' }],
  },
  'a command that fails is said in its last line, and its server taken back once it works': {
    files: claude({ a: { command: 'a' } }),
    fails: { 1: ['codex'] },
    steps: [{ do: 'on' }, { do: 'off', takeBack: true }, { do: 'off', takeBack: true }],
  },
  'a command that fails as it is turned on, in its last line': {
    files: claude({ a: { command: 'a' } }),
    answers: { codex: { code: 2, output: 'warming up\nno permission to write\n' } },
    steps: [{ do: 'on' }, { do: 'reconcile' }],
  },
  'how the servers stand, as each agent lists them': {
    answers: {
      claude: {
        code: 0,
        output: [
          'Checking MCP server health…',
          '',
          'linear: https://mcp.linear.app/mcp (HTTP) - ⚠ Needs authentication',
          'playwright: npx @playwright/mcp@latest - ✓ Connected',
          'notion: https://mcp.notion.com/mcp (HTTP) - ✗ Failed to connect',
          'bogus: definitely-not-a-command x - y - ✘ Failed to connect — ENOENT: Executable not found in $PATH: "definitely-not-a-command"',
          'odd: something - ⁇ Beyond words',
          'not a server line at all',
        ].join('\n'),
      },
      'codex mcp list --json': {
        code: 0,
        output: JSON.stringify([
          { name: 'linear', enabled: true, transport: { type: 'streamable_http', url: 'https://a' }, auth_status: 'not_logged_in' },
          { name: 'tok', enabled: true, transport: { type: 'streamable_http', url: 'https://a' }, auth_status: 'bearer_token' },
          { enabled: true },
          'odd',
        ]),
      },
      opencode: { code: 0, output: '✗ notion  failed: Connection closed' },
    },
    steps: [
      { do: 'check' },
      { do: 'note', agent: 'claude', name: 'notion', status: 'failed', why: '  MCP server notion failed to start:\n Connection closed ' },
      { do: 'note', agent: 'claude', name: 'linear', status: 'connected' },
      { do: 'note', agent: 'claude', name: 'github', status: 'pending' },
      { do: 'note', agent: 'codex', name: 'github', status: 'needs-auth', why: 'Sign in' },
      { do: 'note', agent: 'codex', name: 'github', status: 'disabled' },
      { do: 'later', hours: 1 },
      { do: 'check' },
    ],
  },
  'what an agent that couldn’t be asked said last is kept a day, and an older Codex is asked for its table': {
    answers: {
      claude: { code: 1, output: 'Checking MCP server health…\n\nlinear: https://a (HTTP) - ✓ Connec' },
      'codex mcp list --json': { code: 2, output: "error: unexpected argument '--json' found" },
      'codex mcp list': { code: 0, output: 'Name    Url        Status   Auth\nlinear  https://a  enabled  Not logged in' },
      opencode: { code: 127, output: 'Its `opencode` command isn’t on this computer.' },
    },
    steps: [
      { do: 'note', agent: 'claude', name: 'a', status: 'connected' },
      { do: 'later', hours: 23 },
      { do: 'check' },
      { do: 'later', hours: 2 },
      { do: 'check' },
    ],
  },
  'records that don’t read are left as they are, and nothing is changed': {
    files: {
      ...claude({ a: { command: 'a' } }),
      [`${PROFILE}/mcp-health.json`]: '{"checkedAt": "2026-11-0',
      [`${PROFILE}/mcp-sync.json`]: '{"on": tr',
      [`${PROFILE}/skill-sync.json`]: '[]',
    },
    steps: [
      { do: 'reconcile' },
      { do: 'on' },
      { do: 'remove', name: 'a' },
      { do: 'note', agent: 'claude', name: 'a', status: 'connected' },
      { do: 'skillsReconcile' },
      { do: 'skillsOn' },
    ],
  },
  'a server added as the person’s own, and taken out of every agent': {
    files: claude({ a: { command: 'a' }, b: { command: 'b' } }),
    steps: [
      {
        do: 'add',
        server: { name: 'linear', url: 'https://mcp.linear.app/mcp', headers: { Authorization: 'Bearer ${LINEAR}' } },
        agents: ['claude'],
      },
      { do: 'add', server: { name: 'gh', command: 'npx', args: ['-y', 'gh-mcp'], env: { MODE: 'fast' } }, agents: ['claude', 'codex'] },
      { do: 'on' },
      { do: 'add', server: { name: 'docs', url: 'https://docs.example/mcp' }, agents: ['claude', 'codex', 'opencode'] },
      { do: 'reconcile' },
      { do: 'signIn', agent: 'claude', name: 'a' },
      { do: 'remove', name: 'a' },
      { do: 'reconcile' },
      { do: 'remove', name: 'nowhere' },
    ],
  },
  'a server that can’t be added': {
    files: { ...claude({ linear: LINEAR }), ...codex({ linear: { url: 'https://mcp.linear.app/mcp' } }) },
    steps: (
      [
        [{ name: 'linear', command: 'x' }, ['claude', 'opencode']],
        [{ name: 'linear', command: 'x' }, ['claude', 'codex', 'opencode']],
        [{ name: 'my server', command: 'x' }],
        [{ name: 'Althar', command: 'x' }],
        [{ name: 'a' }],
        [{ name: 'a', url: ' ', command: '' }],
        [{ name: 'a', url: 'https://a.example', command: 'x' }],
        [{ name: 'a', url: 'ftp://a.example' }],
        [{ name: 'a', url: 'not an address' }],
        [{ name: 'a', command: 'x', headers: { 'X-A': 'b' } }],
        [{ name: 'a', url: 'https://a.example', args: ['x'] }],
        [{ name: 'a', url: 'https://a.example', env: { A: 'b' } }],
        [{ name: 'a', url: 'https://a.example', headers: { 'X A': 'b' } }],
        [{ name: 'a', command: 'x', env: { '1A': 'b' } }],
        [{ name: 'a', command: 'x' }, []],
      ] as ReadonlyArray<[Parameters<typeof addServer>[1], ReadonlyArray<SyncedAgent>?]>
    ).map(([server, agents = ['opencode']]) => ({ do: 'add', server, agents })),
  },
  'added to the others where one can’t be changed, and taken out of them': {
    files: opencode({ a: { type: 'local', command: ['a'] } }),
    fails: { 0: ['codex'], 3: ['claude'] },
    steps: [
      { do: 'add', server: { name: 'b', command: 'b' }, agents: ['claude', 'codex', 'opencode'] },
      { do: 'add', server: { name: 'web', url: 'https://web.example/mcp', headers: { 'X-Team': 'web' } }, agents: ['claude', 'codex'] },
      { do: 'on' },
      { do: 'remove', name: 'a' },
      { do: 'reconcile' },
    ],
  },
  'not added where a command is missing, or fails without a word, or its settings can’t be read': {
    files: { [OPENCODE]: '{ not json' },
    answers: { claude: { code: 127, output: 'not found' }, codex: { code: 1, output: '' } },
    steps: [{ do: 'add', server: { name: 'b', command: 'b' }, agents: ['claude', 'codex', 'opencode'] }],
  },
  'each skill is linked where it isn’t seen, only its own links taken out, and one the person unlinked stays out': {
    files: {
      ...skill(IN.claude, 'design-review'),
      ...skill(IN.claude, 'b'),
      ...skill(IN.opencode, 'impeccable'),
      ...skill(IN.codex, 'improve'),
    },
    steps: [
      { do: 'skillsReconcile' },
      { do: 'skillsOn' },
      { do: 'keepSkillOut', agent: 'codex', name: 'design-review' },
      { do: 'write', files: { [`${IN.codex}/b`]: null } },
      { do: 'skillsReconcile' },
      { do: 'putSkillBack', agent: 'codex', name: 'b' },
      { do: 'skillsOff', takeBack: true },
    ],
  },
  'a skill kept out before it is linked, and the links left in as the person’s': {
    files: skill(IN.claude, 'notes'),
    steps: [
      { do: 'keepSkillOut', agent: 'codex', name: 'notes' },
      { do: 'skillsOn' },
      { do: 'putSkillBack', agent: 'codex', name: 'notes' },
      { do: 'skillsOff', takeBack: false },
      { do: 'write', files: { [`${IN.codex}/notes`]: null } },
      { do: 'skillsReconcile' },
    ],
  },
  'a skill in two versions waits for a pick, which never replaces a folder of the person’s': {
    files: {
      ...skill(IN.claude, 'notes', 'new version'),
      ...skill(IN.codex, 'notes', 'old version'),
      ...skill(IN.claude, 'same', 'one'),
      ...skill(IN.codex, 'same', 'one'),
    },
    steps: [{ do: 'skillsOn' }, { do: 'pickSkill', name: 'notes', way: 'claude' }, { do: 'pickSkill', name: 'notes', way: 'apart' }],
  },
  'a link of the person’s own is pointed at the version they picked': {
    files: { ...skill(IN.claude, 'notes', 'new'), ...skill('my-skills', 'notes', 'old'), [`${IN.codex}/notes`]: '-> my-skills/notes' },
    steps: [{ do: 'skillsOn' }, { do: 'pickSkill', name: 'notes', way: 'claude' }],
  },
  'a link of the person’s own is pointed back as the switch goes off, or the skill is kept out': {
    files: { ...skill(IN.claude, 'notes', 'new'), ...skill('my-skills', 'notes', 'old'), [`${IN.codex}/notes`]: '-> my-skills/notes' },
    steps: [
      { do: 'skillsOn' },
      { do: 'pickSkill', name: 'notes', way: 'claude' },
      { do: 'keepSkillOut', agent: 'codex', name: 'notes' },
      { do: 'putSkillBack', agent: 'codex', name: 'notes' },
      { do: 'skillsOff', takeBack: true },
    ],
  },
  'a link of Althar’s the person points elsewhere is theirs, and the pick asked again': {
    files: {
      ...skill(IN.claude, 'notes', 'new'),
      ...skill('my-skills', 'notes', 'old'),
      ...skill('mine', 'notes', 'mine'),
      [`${IN.codex}/notes`]: '-> my-skills/notes',
    },
    steps: [
      { do: 'skillsOn' },
      { do: 'pickSkill', name: 'notes', way: 'claude' },
      { do: 'write', files: { [`${IN.codex}/notes`]: '-> mine/notes' } },
      { do: 'skillsReconcile' },
      { do: 'skillsOff', takeBack: true },
    ],
  },
  'a link Althar stopped in the middle of is pointed back, then made again': {
    files: { ...skill(IN.claude, 'notes', 'new'), ...skill('my-skills', 'notes', 'old'), ...linking({ began: true }) },
    steps: [{ do: 'skillsReconcile' }, { do: 'skillsOff', takeBack: true }],
  },
  'a link Althar had made as it stopped is its own': {
    files: {
      ...skill(IN.claude, 'notes', 'new'),
      ...skill('my-skills', 'notes', 'old'),
      [`${IN.codex}/notes`]: `-> ${IN.claude}/notes`,
      ...linking({ began: true }),
    },
    steps: [{ do: 'skillsReconcile' }, { do: 'skillsOff', takeBack: true }],
  },
  'a folder there that isn’t a skill is never linked over': {
    files: { ...skill(IN.claude, 'notes'), [`${IN.codex}/notes/README.md`]: 'the person’s own' },
    steps: [{ do: 'skillsOn' }, { do: 'skillsOff', takeBack: true }],
  },
}

describe.skipIf(process.platform === 'win32')('the person’s servers and skills in each of their agents, step by step', () => {
  for (const [name, given] of Object.entries(CASES))
    it(name, async () => {
      const { input, output } = await play(given)
      vector(name, input, output)
    })
  afterAll(kept)
})
