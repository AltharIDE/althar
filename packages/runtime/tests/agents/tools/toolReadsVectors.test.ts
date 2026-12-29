import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ToolRole } from '@althar/contracts'
import { readInstalls, withInstall, writeInstalls } from '@althar/skills'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { treeOf } from '../../../../provider-adapters/tests/vectors/stagedTree'
import { clean, install, run } from '../../../../skills/tests/support'
import { agentTools, heldSkillsFor, serversFor } from '../../../src/agents/tools/agentTools'
import { forgetProbes } from '../../../src/agents/tools/mcpProbe'
import { serverDetail } from '../../../src/coordinator/tools/mcpAdd'
import { RuntimeConfig } from '../../../src/store/instance/config'
import { stringify } from '../../support/agentHome'
import { DEVICE, type Ground, overGround, PERSON } from '../../support/agentVectors'

/*
 * What is read of the person's servers and skills, for the Rust to read the same (apps/runtime/crates/place/tests/agents/
 * tool_reads.rs): what Settings shows of them, a server opened out, and the servers and skills a session is given or not,
 * each over a home, a skill store and a project's own files. Nothing here changes a file. Every value made up.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/tool-reads.json', import.meta.url))

type Ask =
  | { readonly shown: string | null }
  | { readonly servers: { readonly role: ToolRole; readonly project: string; readonly http: boolean; readonly own: boolean } }
  | { readonly held: { readonly role: ToolRole; readonly project: string } }
  | { readonly detail: { readonly name: string; readonly repository: string | null } }

const asked = (ask: Ask) =>
  Effect.gen(function* () {
    if ('shown' in ask) return yield* agentTools(ask.shown)
    if ('servers' in ask) return yield* serversFor(ask.servers.role, ask.servers.project, ask.servers.http, ask.servers.own)
    if ('held' in ask) {
      const { names, agent } = yield* heldSkillsFor(ask.held.role, ask.held.project)
      return { names: [...names].toSorted(), agent }
    }
    return yield* serverDetail(ask.detail.name, ask.detail.repository).pipe(
      Effect.catchTag('ServerRefused', ({ code }) => Effect.succeed({ refused: code })),
    )
  })

const gave = (ground: Ground, asks: ReadonlyArray<Ask>) =>
  overGround(ground, (folder) =>
    Effect.gen(function* () {
      forgetProbes()
      const config = {
        ...(yield* RuntimeConfig),
        agentConfigs: { homeDir: join(folder, 'home'), folder: join(folder, 'profile') },
        skills: { root: join(folder, 'skills') },
      }
      return yield* Effect.forEach(asks, asked).pipe(Effect.provideService(RuntimeConfig, config))
    }),
  )

const id = (kind: string, n: number) => `${kind}_${String(n).padStart(32, '0')}`
const ONE = id('proj', 1)
const TWO = id('proj', 2)

/** A project with one repository, in a folder of the case's. */
const project = (n: number, archived = false) => {
  const at = `2026-11-01T0${n}:00:00.000Z`
  return [
    `INSERT INTO projects (id, name, slug, created_by_actor_id, created_at, archived_at) VALUES ('${id('proj', n)}', 'P${n}', 'p${n}', '${PERSON}', '${at}', ${archived ? `'${at}'` : 'NULL'})`,
    `INSERT INTO repository_bindings (id, project_id, slug, role, display_name, created_at) VALUES ('${id('repo', n)}', '${id('proj', n)}', 'r${n}', 'primary', 'R${n}', '${at}')`,
    `INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at) VALUES ('${id('loc', n)}', '${id('proj', n)}', '${id('repo', n)}', '${DEVICE}', 'existing_checkout', '$FOLDER/repo${n}', 'available', '${at}')`,
  ]
}
const chosen = (tools: unknown) =>
  `INSERT INTO settings (key, value, updated_at) VALUES ('agent_tools', '${typeof tools === 'string' ? tools : JSON.stringify(tools)}', '2026-11-01T09:00:00.000Z')`

const AT = '2026-11-02T08:00:00.000Z'
const CLAUDE = 'home/.claude.json'
const CODEX = 'home/.codex/config.toml'
const OPENCODE = 'home/.config/opencode/opencode.json'
const servers = (mcpServers: unknown) => JSON.stringify({ mcpServers }, null, 2)
const codex = (mcp_servers: unknown) => stringify({ mcp_servers })

/** An MCP server of two tools, as a shell script. */
const TWO_TOOLS = `#!/bin/sh
read -r asked
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{}}}'
read -r asked
read -r asked
echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"a"},{"name":"b"}]}}'
read -r asked
`

/** Each kind of server, one set up two ways, one off, and an agent whose file can't be read. */
const MIXED: Ground = {
  env: { MADE_UP: 'made-up-for-a-test' },
  files: {
    [CLAUDE]: servers({
      althar: { type: 'stdio', command: 'althar-mcp' },
      local: { type: 'stdio', command: 'srv', env: { KEY: '${MADE_UP}', GONE: '${NOT_SET}', MODE: 'one' } },
      web: { type: 'http', url: 'https://web.example/mcp', headers: { Authorization: 'Bearer ${MADE_UP}', 'X-Team': 'web' } },
      events: { type: 'sse', url: 'https://events.example/sse' },
      twice: { type: 'stdio', command: 'one', args: ['--at', 'a b'] },
      written: { type: 'stdio', command: 'written', env: { API_TOKEN: 'made-up-for-a-test' } },
    }),
    [CODEX]: codex({
      local: { command: 'srv-codex' },
      hosted: { url: 'https://hosted.example/mcp', bearer_token_env_var: 'MADE_UP' },
      lost: { url: 'https://lost.example/mcp', bearer_token_env_var: 'NOT_SET' },
      quiet: { command: 'quiet', enabled: false },
      twice: { command: '/opt/two' },
    }),
    [OPENCODE]: '{ "mcp": { oops',
  },
}

/** The same two servers in Claude Code and Codex, as each was last heard of. */
const heardOf = (health: unknown): Ground => ({
  files: {
    [CLAUDE]: servers({ linear: { type: 'http', url: 'https://mcp.linear.app/mcp' }, local: { type: 'stdio', command: 'srv' } }),
    [CODEX]: codex({ linear: { url: 'https://mcp.linear.app/mcp' }, local: { command: 'srv' } }),
    'profile/mcp-health.json': JSON.stringify(health),
  },
})

const own = (mcpServers: unknown, more: Ground = {}): Ground => ({
  ...more,
  files: {
    [CLAUDE]: servers({ local: { command: 'srv' } }),
    'repo1/.mcp.json': servers(mcpServers),
    'repo2/.mcp.json': '{ "mcpServers": [',
    'repo3/.mcp.json': servers({ put: { command: 'away' } }),
    ...more.files,
  },
  seed: [...project(1), ...project(2), ...project(3, true), ...(more.seed ?? [])],
})
const OWN = {
  docs: { command: 'docs-mcp', args: ['--serve'] },
  local: { command: 'repo-local' },
  althar: { command: 'not-althar' },
  far: { type: 'http', url: 'https://far.example/mcp' },
}

const skillMd = (name: string, description = `Use when testing ${name}.`) =>
  `---\nname: ${name}\ndescription: ${description}\n---\nDo ${name}.\n`

/** A store with one skill from GitHub, one that is also in Claude Code's folder, and one off. */
const storeFiles = async () => {
  const store = mkdtempSync(join(tmpdir(), 'althar-reads-store-'))
  await install(store, 'alpha', { 'SKILL.md': skillMd('alpha', 'From GitHub.') })
  await install(store, 'shared', { 'SKILL.md': skillMd('shared', 'The store’s own.') })
  await install(store, 'resting', { 'SKILL.md': skillMd('resting') }, false)
  const installs = await run(readInstalls(store))
  const alpha = installs.installs.find((one) => one.id === 'alpha')!
  const from = { source: 'github' as const, repo: 'someone/skills', subpath: 'skills/alpha', ref: 'main', sha: 'a'.repeat(40) }
  await run(writeInstalls(store, withInstall(installs, { ...alpha, ...from })))
  const files = Object.entries(treeOf(store)).flatMap(([path, one]) => {
    const text = typeof one === 'string' ? one : 'text' in one ? one.text : undefined
    return text === undefined ? [] : [[`skills/${path}`, text] as const]
  })
  await clean(store)
  return Object.fromEntries(files)
}

const plugin = (name: string) => `home/.claude/plugins/cache/market/${name}/1.0.0`

/** Skills in each place one is kept: each agent's folder, a plugin on and one off, the store, and a repository. */
const skilled = (store: Readonly<Record<string, string>>, more: ReadonlyArray<string> = []): Ground => ({
  files: {
    ...store,
    'home/.claude/skills/impeccable/SKILL.md': skillMd('impeccable', 'Design that holds up.'),
    'home/.claude/skills/shared/SKILL.md': skillMd('shared', 'In the store too.'),
    'home/.agents/skills/write-docs/SKILL.md': skillMd('docs-writer', 'Docs.'),
    'home/.config/opencode/skills/tidy/SKILL.md': skillMd('tidy'),
    [`${plugin('superpowers')}/skills/leap/SKILL.md`]: skillMd('leap'),
    [`${plugin('quiet')}/skills/hush/SKILL.md`]: skillMd('hush'),
    'home/.claude/plugins/installed_plugins.json': JSON.stringify({
      version: 2,
      plugins: Object.fromEntries(
        ['superpowers', 'quiet'].map((name) => [
          `${name}@market`,
          [{ scope: 'user', installPath: `$FOLDER/${plugin(name)}`, version: '1.0.0' }],
        ]),
      ),
    }),
    'home/.claude/settings.json': JSON.stringify({ enabledPlugins: { 'superpowers@market': true, 'quiet@market': false } }),
    'repo1/.claude/skills/repo-rules/SKILL.md': skillMd('repo-rules', 'How this repository is worked on.'),
  },
  seed: [...project(1), ...project(2), ...more],
})

const everyRole = (project: string): ReadonlyArray<Ask> =>
  (['lead', 'reviewer', 'coordinator'] as const).flatMap((role) => [
    { servers: { role, project, http: true, own: true } },
    { held: { role, project } },
  ])

/** A skill that doesn't load, as a setup check kept it. */
const unloaded = (agent: 'claude' | 'codex', path: string, why: string) => {
  const name = path.split('/').at(-2)
  return { agent, kind: 'skill', name, where: `~/${path}`, why, loads: agent === 'claude', by: null, at: AT, file: `$FOLDER/home/${path}` }
}

const cases: ReadonlyArray<readonly [name: string, ground: () => Ground | Promise<Ground>, asks: ReadonlyArray<Ask>]> = [
  ['nothing set up at all', () => ({}), [{ shown: null }, ...everyRole(ONE), { detail: { name: 'a', repository: null } }]],
  [
    'servers of each kind, one two ways, one off, and an agent whose file can’t be read',
    () => MIXED,
    [
      { shown: null },
      { shown: ONE },
      { servers: { role: 'lead', project: ONE, http: true, own: true } },
      { servers: { role: 'lead', project: ONE, http: false, own: true } },
      ...['local', 'twice', 'written', 'quiet', 'nowhere'].map((name) => ({ detail: { name, repository: null } })),
    ],
  ],
  [
    'how each agent’s sign-in stands, and why a server last failed',
    () =>
      heardOf({
        checkedAt: '2026-11-02T08:00:00.000Z',
        servers: {
          linear: {
            claude: { status: 'connected', at: '2026-11-02T08:00:00.000Z' },
            codex: { status: 'needs-auth', at: '2026-11-02T08:00:00.000Z' },
            opencode: { status: 'failed', why: 'not there', at: '2026-11-02T08:30:00.000Z' },
          },
          local: {
            claude: { status: 'failed', why: 'spawn srv ENOENT', at: '2026-11-02T07:00:00.000Z' },
            codex: { status: 'failed', why: 'exited with code 1', at: '2026-11-02T08:00:00.000Z' },
          },
        },
      }),
    [{ shown: null }, { detail: { name: 'local', repository: null } }],
  ],
  [
    'a server connected that runs as a command, and one whose agent says it takes no sign-in',
    () =>
      heardOf({
        checkedAt: '2026-11-02T08:00:00.000Z',
        servers: {
          local: { claude: { status: 'connected', at: '2026-11-02T08:00:00.000Z' } },
          linear: {
            claude: { status: 'failed', at: '2026-11-02T08:00:00.000Z' },
            codex: { status: 'unknown', signIn: 'none', at: '2026-11-02T08:00:00.000Z' },
          },
        },
      }),
    [{ shown: null }],
  ],
  [
    'servers copied, kept out and set aside, as they stand',
    () => ({
      files: {
        [CLAUDE]: servers({ a: { command: 'a' }, b: { command: 'b' }, c: { command: 'c' } }),
        [CODEX]: codex({ a: { command: 'a' } }),
        'profile/mcp-sync.json': JSON.stringify({
          on: false,
          added: [{ agent: 'codex', spec: { name: 'a', transport: 'stdio', command: 'a' }, at: '2026-11-01T08:00:00.000Z' }],
          keptOut: { claude: [], codex: ['b'], opencode: [] },
          seen: { claude: ['a', 'b', 'c'], codex: ['a'], opencode: [] },
          picks: { c: 'apart' },
          since: [
            { id: 'one', at: '2026-11-01T08:00:00.000Z', server: 'a', kind: 'copied', from: 'claude', to: ['codex'] },
            { id: 'two', at: '2026-11-01T07:00:00.000Z', server: 'b', kind: 'tookOut', from: 'codex', to: [], undone: true },
          ],
          errors: ['Codex: it failed'],
        }),
      },
    }),
    [{ shown: null }, { detail: { name: 'a', repository: null } }, { detail: { name: 'b', repository: null } }],
  ],
  [
    'the roles and projects a server was chosen for',
    () => ({
      ...heardOf({}),
      seed: [
        ...project(1),
        chosen({
          server: {
            linear: { all: ['reviewer'], projects: { [TWO]: ['lead'] } },
            local: { all: ['lead', 'reviewer'], projects: { [ONE]: [] } },
          },
          skill: {},
        }),
      ],
    }),
    [{ shown: null }, { shown: ONE }, { shown: TWO }, ...everyRole(ONE), ...everyRole(TWO)],
  ],
  [
    'roles that can’t be read give no role anything',
    () => ({ ...heardOf({}), seed: [chosen('not json')] }),
    [{ shown: null }, { servers: { role: 'coordinator', project: ONE, http: true, own: true } }],
  ],
  [
    'a repository’s own servers, off until they are turned on',
    () => own(OWN),
    [
      { shown: null },
      { shown: ONE },
      { shown: TWO },
      ...everyRole(ONE),
      { detail: { name: 'docs', repository: ONE } },
      { detail: { name: 'far', repository: ONE } },
      { detail: { name: 'docs', repository: TWO } },
      { detail: { name: 'docs', repository: null } },
    ],
  ],
  [
    'a repository’s own servers turned on in their project, and never given to a review from outside it',
    () =>
      own(OWN, {
        files: { 'bin/docs-mcp': TWO_TOOLS },
        seed: [
          chosen({
            server: { [`@${ONE}/docs`]: { all: ['lead'] }, [`@${ONE}/local`]: { all: ['lead'] }, [`@${ONE}/far`]: { all: ['reviewer'] } },
            skill: {},
          }),
        ],
      }),
    [
      { shown: ONE },
      ...everyRole(ONE),
      ...everyRole(TWO),
      { servers: { role: 'lead', project: ONE, http: true, own: false } },
      { detail: { name: 'docs', repository: ONE } },
    ],
  ],
  [
    'a server opened out, its tools counted by Althar’s own check',
    () => ({
      files: {
        [CLAUDE]: servers({
          docs: {
            command: 'docs-mcp',
            args: ['--key', 'made-up-for-a-test', '--port=80'],
            env: { DOCS_TOKEN: 'made-up-for-a-test', MODE: 'x' },
          },
        }),
        'bin/docs-mcp': TWO_TOOLS,
      },
    }),
    [{ detail: { name: 'docs', repository: null } }],
  ],
  [
    'skills from every place, as one list, and those held back from each role',
    async () => skilled(await storeFiles()),
    [{ shown: null }, { shown: ONE }, { shown: TWO }, { held: { role: 'lead', project: ONE } }],
  ],
  [
    'skills given to some roles, and pressed out of a project',
    async () =>
      skilled(await storeFiles(), [
        chosen({
          server: {},
          skill: {
            alpha: { all: ['reviewer'] },
            impeccable: { all: ['coordinator'] },
            'write-docs': { all: ['lead', 'coordinator'] },
            tidy: { projects: { [ONE]: [] } },
            [`@${ONE}/repo-rules`]: { all: ['reviewer'] },
          },
        }),
      ]),
    [{ shown: null }, { shown: ONE }, ...everyRole(ONE), ...everyRole(TWO)],
  ],
  [
    'what doesn’t load of the setup, on the skill’s own tile where one is of its file',
    () => ({
      files: {
        'home/.claude/skills/odd/SKILL.md': skillMd('odd'),
        'home/.claude/skills/notes/SKILL.md': 'one\n',
        'home/.agents/skills/notes/SKILL.md': 'two\n',
        'home/.agents/skills/solo/SKILL.md': 'none\n',
        'home/.codex/skills/lonely/SKILL.md': skillMd('lonely'),
        'profile/setup-health.json': JSON.stringify({
          checkedAt: AT,
          parts: [
            unloaded('claude', '.claude/skills/odd/SKILL.md', 'Its frontmatter can’t be read.'),
            unloaded('codex', '.agents/skills/notes/SKILL.md', 'It has no frontmatter.'),
            unloaded('codex', '.agents/skills/solo/SKILL.md', 'It has no frontmatter, so Codex leaves it out.'),
            { ...unloaded('codex', '.codex/skills/lonely/SKILL.md', 'Codex leaves it out: invalid YAML'), by: 'codex' },
            {
              agent: 'claude',
              kind: 'hook',
              name: 'hooks.PreToolUse[0]',
              where: '~/.claude/settings.json',
              why: 'It never runs.',
              loads: false,
              by: null,
              at: AT,
              file: '$FOLDER/home/.claude/settings.json',
            },
            { kind: 'hook', name: 'half a part' },
          ],
        }),
      },
    }),
    [{ shown: null }],
  ],
]

describe.skipIf(process.platform === 'win32')('the person’s servers and skills, as they are read', () => {
  for (const [name, ground, asks] of cases)
    it.effect(name, () =>
      Effect.gen(function* () {
        const given = yield* Effect.promise(async () => ground())
        vector(name, { ground: given, asks }, yield* gave(given, asks))
      }),
    )
  afterAll(kept)
})
