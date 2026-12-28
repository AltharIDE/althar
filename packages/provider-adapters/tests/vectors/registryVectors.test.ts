import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { assert, describe, it } from '@effect/vitest'

import type { AcpConnection } from '../../src/registry/catalog'
import type { AgentDefinition, LaunchSpec, SessionOptions } from '../../src/registry/registry'
import { at, PLACES, repository } from './registryData'

/*
 * What the registry's entries work out, for the Rust to work out the same (apps/runtime/crates/agents/tests/agents/
 * vectors/registry.rs): each case is what one agent is asked, on one system, and its answer. The entries themselves are
 * data the Rust reads (`registryData.test.ts`); these are the ways of it.
 */

const file = (name: string) => new URL(`../../../../apps/runtime/crates/agents/tests/vectors/${name}`, import.meta.url)

/** What agents' own commands have printed, and what they might. */
const OUTPUTS: ReadonlyArray<string> = [
  '',
  'not json',
  '{"loggedIn":true,"authMethod":"claude.ai","loginExpiresAt":"2026-12-01T10:00:00.000Z"}',
  '{"loggedIn":true,"authMethod":"claude.ai","loginExpiresAt":"2026-12-01T10:00:00Z"}',
  '{"loggedIn":true,"authMethod":"claude.ai","loginExpiresAt":"2026-12-01T10:00:00.5+02:00"}',
  '{"loggedIn":true,"authMethod":"claude.ai","loginExpiresAt":"2026-12-01"}',
  '{"loggedIn":true,"authMethod":"claude.ai","loginExpiresAt":"soon"}',
  '{"loggedIn":true,"authMethod":"claude.ai","loginExpiresAt":null}',
  '{"loggedIn":false,"authMethod":"none"}',
  '{"loggedIn":"yes","authMethod":"console"}',
  '{"authMethod":7}',
  '[]',
  'null',
  'Logged in using ChatGPT',
  'Logged in using an API key - sk-***',
  'NOT LOGGED IN',
  'Not logged in\nLogged in',
  '2 credentials',
  '1 credential',
  '0 credentials',
  'no credentials',
  '[{"id":"opencode-go","name":"Go","connections":[{"id":"b","type":"key","method":"KEY"},{"id":"a","type":"key","method":"key"}]}]',
  'Listing\n[{"id":"opencode","name":"OpenCode Console","connections":[{"id":"c","method":"key","status":{"status":"needs_auth"}}]},{"id":"openai","name":"","connections":[{"method":"ChatGPT-plus"}]},{"id":"xai","name":"xAI","connections":[{"id":4,"method":"sso"}]},{"id":"none","connections":[]},{"name":"nameless","connections":[{}]},7]\n',
  '[{"id":"a","connections":[]}]',
  '[1, 2',
  '3 credentials [not json]',
  'Location plugins did not finish activating',
  'opencode auth list\n\nOptions:\n  -h, --help  show help',
  'Unknown argument: standalone [x]',
  'You are logged in with grok.com\nDefault model: grok',
  'Authenticated via XAI_API_KEY',
  'You are not authenticated.',
  'Using a deployment key',
  'No providers configured',
  'kimi: default',
]

const OPTIONS: Readonly<Record<string, SessionOptions>> = {
  none: {},
  web: { web: true },
  'no web': { web: false },
  'web but offline': { web: true, offline: true },
  offline: { offline: true },
  untrusted: { untrusted: true },
  'untrusted, offline, with skills': { untrusted: true, offline: true, skills: '/skills/run' },
  'up front': {
    sandbox: {
      commands: ['bun run', 'npx playwright'],
      hosts: ['example.com'],
      deniedHosts: ['never.example'],
      writes: ['~/.cache/electron', '~/.ssh', '~/.ssh/x', '~/.config', '~/../x', '/abs', '~/', '~/.cache/ms-playwright//', '~/.npmrc/'],
    },
  },
  'nothing up front': { sandbox: { commands: [], hosts: [], deniedHosts: [], writes: [] } },
  contained: { contained: { folder: '/c', reads: { allowed: ['/r'], denied: ['/home/.ssh', '/d'] } }, skills: '/s' },
  'contained, with hosts denied': {
    contained: { folder: '/c', reads: { allowed: [], denied: [] } },
    sandbox: { commands: ['x'], hosts: [], deniedHosts: ['never.example'] },
  },
  'contained but offline': { offline: true, contained: { folder: '/c', reads: { allowed: [], denied: [] } } },
  'contained but untrusted': { untrusted: true, contained: { folder: '/c', reads: { allowed: [], denied: [] } } },
  'a sandbox elsewhere starts': { sandboxStarts: true },
  'a sandbox elsewhere does not': { sandboxStarts: false },
  'held skills': {
    heldSkills: [{ name: 'deploy', called: 'Deploy it' }, { name: 'tools:review' }, { name: 'deploy' }, { name: '12' }, { name: '2' }],
  },
  "a plugin's skill held": { heldSkills: [{ name: 'tools:review', called: 'Review' }], web: true },
}

/** The files of a repository two folders deep and a home folder, which agents' own servers are named in. */
const FILES: Readonly<Record<string, string>> = {
  'home/.codex/config.toml':
    '[mcp_servers.github]\ncommand = "gh-mcp"\n[mcp_servers.althar]\ncommand = "a"\n[mcp_servers."dotted.name"]\nurl = "u"\n[mcp_servers.9]\nurl = "https://nine.example"\n[mcp_servers.odd]\nargs = []\n',
  'work/config.toml': 'mcp_servers = { linear = { url = "https://linear.example/mcp" } }\n',
  'repo/.codex/config.toml': '[mcp_servers.github]\nurl = "https://other.example"\n[mcp_servers.repo]\ncommand = "r"\n',
  'repo/packages/.codex/config.toml': 'not toml',
  'home/.config/opencode/opencode.json': '{"mcp":{"github":{"type":"remote"},"7":{},"althar":{}}}',
  'home/.config/opencode/opencode.jsonc': '{ // said "here"\n "mcp": { "linear": { "url": "https://x/*y*/", }, }, /* end */ }',
  'home/.opencode/opencode.json': '{"mcp":["a"]}',
  'repo/opencode.json': '{"mcp":{"repo":{}}}',
  'repo/packages/ui/.opencode/opencode.jsonc': '{"mcp":{"ui":{}, "github": {}}}',
  'other/opencode.json': '{"mcp":{"other":{}}}',
  'xdg/opencode/config.json': '{"mcp":{"xdg":null}}',
}

const ENVIRONMENTS: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  'nothing set': {},
  'homes set': {
    CLAUDE_CONFIG_DIR: '<root>/work',
    CODEX_HOME: '<root>/work',
    XDG_CONFIG_HOME: '<root>/xdg',
    OPENCODE_CONFIG_DIR: '<root>/other',
    XDG_DATA_HOME: '<root>/data',
    COPILOT_HOME: '<root>/copilot',
    CODEX_ACCOUNTS_HOME: '~odd/../accounts',
  },
  'homes set to nothing': {
    CLAUDE_CONFIG_DIR: '',
    CODEX_HOME: '',
    XDG_CONFIG_HOME: '',
    OPENCODE_CONFIG_DIR: '',
    XDG_DATA_HOME: '',
    CODEX_ACCOUNTS_HOME: '',
  },
  'no project config': { OPENCODE_DISABLE_PROJECT_CONFIG: '1', OPENCODE_CONFIG: '<root>/other/opencode.json' },
}

const NAMES = [
  'settings.json',
  'CLAUDE.md',
  'AGENTS.md',
  'auth.json',
  '.credentials.json',
  'skills',
  'opencode',
  'mise',
  'config.toml',
  'GEMINI.md',
  'commands',
]

/** A command as both sides say it, an adapter's file by its package. */
const saidOf = (spec: LaunchSpec | undefined) =>
  spec && {
    command: spec.command,
    args: spec.args.map((arg) => {
      const found = /^.*node_modules[\\/](@agentclientprotocol[\\/][^\\/]+)[\\/](.*)$/.exec(arg)
      return found === null ? arg : `<${found[1]}>/${found[2]}`
    }),
    env: spec.env ?? {},
    inheritEnv: spec.inheritEnv ?? [],
    privateTemp: spec.privateTemp === true,
    onDevice: spec.onDevice === undefined ? null : spec.onDevice({ cwd: '/w', env: { A: '1' } }),
  }

/** Every command an agent runs. */
const commandsOf = (agent: AgentDefinition) => ({
  launch: agent.native === undefined ? saidOf(agent.launch('<node>')) : null,
  version: saidOf(agent.version?.('<node>')) ?? null,
  usageLimits: saidOf(agent.usageLimits?.('<node>')) ?? null,
  usage: saidOf(agent.usage?.run('<node>')) ?? null,
  status: saidOf(agent.signIn.status?.('<node>')) ?? null,
  statusFallback: saidOf(agent.signIn.statusFallback?.('<node>')) ?? null,
  credentials: saidOf(agent.signIn.credentials?.('<node>')) ?? null,
  inApp: agent.signIn.inApp === undefined || agent.signIn.inApp.kind === 'copilot-device' ? null : saidOf(agent.signIn.inApp.run('<node>')),
  signOut: saidOf(agent.signIn.logout?.run('<node>')) ?? null,
  login: agent.signIn.login,
})

const connection: AcpConnection = {
  id: 'acp-mine',
  name: 'Mine',
  command: 'mine',
  args: ['acp'],
  env: { MINE: '1' },
  mode: 'ask',
  readerMode: null,
  modeOption: 'mode',
  modelOption: 'model',
  effortOption: null,
  held: { yolo: 'off', '2': 'x' },
  registryId: 'goose',
  registryVersion: '1.0.0',
}

// Left out on Windows, whose own paths Node would read these made-up ones by.
describe.skipIf(process.platform === 'win32')('what the registry’s entries work out', () => {
  it('is what the vectors say, on each system', async () => {
    const { vector: record, kept } = vectors(file('registry.json'))
    /** Each question with an answer, and every place it is the answer on: most are the same everywhere. */
    const asked = new Map<
      string,
      { readonly name: string; readonly places: string[]; readonly question: object; readonly answer: unknown }
    >()
    const vector = (
      name: string,
      { place, ...question }: { readonly place: string } & Readonly<Record<string, unknown>>,
      answer: unknown,
    ) => {
      const key = JSON.stringify([question, answer])
      const same = asked.get(key)
      if (same === undefined) asked.set(key, { name, places: [place], question, answer })
      else if (!same.places.includes(place)) same.places.push(place)
    }
    const { root, cwd } = repository()
    for (const [name, text] of Object.entries(FILES)) {
      mkdirSync(dirname(join(root, name)), { recursive: true })
      writeFileSync(join(root, name), text)
    }
    const home = join(root, 'home')
    const out = (value: unknown) => JSON.parse((JSON.stringify(value) ?? 'null').replaceAll(root, '<root>')) as unknown
    const here = (env: Readonly<Record<string, string>>) =>
      Object.fromEntries(Object.entries(env).map(([name, value]) => [name, value.replace('<root>', root)]))
    const socket = process.env.SSH_AUTH_SOCK
    const path = process.env.PATH
    try {
      for (const place of PLACES)
        await at(place, async () => {
          const { agents } = await import('../../src/registry/registry')
          const { usingLocated } = await import('../../src/programs/installs')
          const on = { place: place.name }
          for (const agent of Object.values<AgentDefinition>(agents)) {
            const ask = (what: string, asked: unknown, answer: unknown) =>
              vector(
                `${place.name}, ${agent.id}, ${what}, ${JSON.stringify(asked)}`,
                { ...on, agent: agent.id, what, ...(asked as object) },
                out(answer) ?? null,
              )
            ask('commands', { found: null }, commandsOf(agent))
            // Paths are this computer's own: a case of Windows' would be of neither.
            if (place.platform === 'win32') continue
            process.env.PATH = '/usr/bin:/bin'
            for (const found of [
              { command: agent.cli?.name ?? 'x', whose: 'theirs' },
              { command: "/it's here/bin/x", whose: 'theirs' },
              { command: '/app/lib/x', whose: 'bundled' },
              { command: '/kept/x', whose: 'althar' },
              { command: 'there', whose: 'theirs', out: true },
            ] as const)
              ask(
                'commands',
                { found },
                commandsOf(
                  usingLocated(
                    agent,
                    () => ({
                      command: found.command,
                      whose: found.whose,
                      ...('out' in found
                        ? {
                            out: (spec) => (starts) => ({
                              command: 'spawn',
                              args: [spec.command, starts.cwd ?? '', ...Object.keys(starts.env)],
                            }),
                          }
                        : {}),
                    }),
                    process.env.FLATPAK_ID,
                  ),
                ),
              )
            if (path === undefined) delete process.env.PATH
            else process.env.PATH = path
            for (const [name, env] of Object.entries(ENVIRONMENTS)) {
              const start = { env: here(env), homeDir: home, cwd }
              ask('home', { env }, agent.home.usual(start.env, home))
              ask('switchers', { env }, agent.strategy.switchers?.(start.env, home) ?? [])
              if (agent.withoutOwnTools !== undefined) ask(`own tools, ${name}`, { env }, agent.withoutOwnTools(start))
              if (agent.skillFolders !== undefined) ask('skill folders', { env }, agent.skillFolders(start))
              if (agent.skillsKeptIn !== undefined) ask('skills kept', { env }, agent.skillsKeptIn(start))
            }
            const inSandbox = { env: {}, homeDir: home, cwd, inSandbox: true }
            ask('own tools', { env: {}, inSandbox: true }, agent.withoutOwnTools?.(inSandbox) ?? {})
            ask('skill folders', { env: {}, inSandbox: true }, agent.skillFolders?.(inSandbox) ?? [])
          }
        })
      // What isn't of a system, once.
      await at({ platform: 'linux' }, async () => {
        const { agents } = await import('../../src/registry/registry')
        const { externalDefinition } = await import('../../src/registry/catalog')
        const connected = externalDefinition(connection)
        vector(
          'connected',
          { place: 'linux', agent: null, what: 'connected', connection },
          {
            commands: commandsOf(connected),
            read: connected.signIn.read('', 0) ?? null,
            modes: connected.modes,
            options: connected.options,
            permissions: connected.permissions,
            cli: connected.cli,
            ownHelpers: connected.ownHelpers,
            knownGaps: connected.knownGaps,
            strategy: connected.strategy,
            accounts: connected.home.accounts,
            commandsSaid: connected.commands,
            skills: connected.skills,
            untrusted: connected.untrustedRepositories,
            meta: connected.sessionMeta?.() ?? null,
          },
        )
        for (const agent of Object.values<AgentDefinition>(agents)) {
          const ask = (what: string, asked: object, answer: unknown) =>
            vector(`${agent.id}, ${what}, ${JSON.stringify(asked)}`, { place: 'linux', agent: agent.id, what, ...asked }, answer ?? null)
          ask('shared', { names: NAMES }, agent.home.shared(NAMES))
          for (const output of OUTPUTS) {
            const { signIn } = agent
            ask(
              'sign-in',
              { output },
              {
                read: signIn.read(output, 0) ?? null,
                readFailed: signIn.read(output, 1) ?? null,
                rejected: [0, 1, null].map((code) => signIn.statusRejected?.(output, code) ?? false),
                paidBy: signIn.paidBy?.(output) ?? null,
                endsAt: signIn.endsAt?.(output) ?? null,
                providers: signIn.providers?.read(output) ?? [],
                notStarted: agent.notStarted?.(output) ?? false,
              },
            )
          }
          if (agent.signIn.providers !== undefined)
            for (const model of ['opencode/x', 'opencode-go/a/b', '/x', 'plain', 'xai/'])
              ask(
                'provider',
                { model },
                {
                  of: agent.signIn.providers.of(model) ?? null,
                  name: agent.signIn.providers.name?.(agent.signIn.providers.of(model) ?? '') ?? null,
                },
              )
        }
      })
      // What a session is told and given, where a sandbox starts and where none does.
      for (const place of PLACES)
        for (const starts of [true, false])
          await at(place, async () => {
            const { agents, probeClaudeSandbox } = await import('../../src/registry/registry')
            await probeClaudeSandbox({ platform: 'darwin', env: {}, exists: () => starts, run: async () => starts })
            for (const agent of Object.values<AgentDefinition>(agents))
              for (const [name, options] of Object.entries(OPTIONS)) {
                const asked = { place: place.name, agent: agent.id, starts, options }
                // Only one whose sandbox is looked at is asked twice.
                if (!starts && agent.contains === undefined) continue
                const said = `${place.name}, ${agent.id}, ${name}, a sandbox that ${starts ? 'starts' : "doesn't"}`
                if (agent.sessionMeta !== undefined)
                  for (const role of ['lead', 'reader'] as const) {
                    const env = role === 'lead' ? {} : { SSH_AUTH_SOCK: '/tmp/agent.sock' }
                    process.env.SSH_AUTH_SOCK = env.SSH_AUTH_SOCK ?? ''
                    vector(
                      `${said}, told as a ${role}`,
                      { ...asked, what: 'meta', role, env },
                      {
                        text: JSON.stringify(agent.sessionMeta(role, options)),
                        holds: agent.holds?.(role, options) ?? null,
                        contains: agent.contains?.() ?? false,
                      },
                    )
                  }
                if (starts && (agent.sessionEnv !== undefined || agent.reviewing?.env !== undefined)) {
                  const own = agent.withoutOwnTools?.({ env: {}, homeDir: home, cwd }) ?? {}
                  for (const [given, base] of [
                    ['', {}],
                    [', beside its own', out(own) as Readonly<Record<string, string>>],
                  ] as const) {
                    const reviewing = agent.reviewing?.env?.(base) ?? {}
                    vector(
                      `${said}, given${given}`,
                      { ...asked, what: 'env', own: base },
                      {
                        session: agent.sessionEnv?.(base, options) ?? {},
                        reviewing,
                        reviewed: agent.sessionEnv?.({ ...base, ...reviewing }, options) ?? {},
                        skills: agent.skills?.via.kind === 'env' ? agent.skills.via.env('/run/skills', base) : {},
                      },
                    )
                  }
                }
              }
          })
    } finally {
      if (socket === undefined) delete process.env.SSH_AUTH_SOCK
      else process.env.SSH_AUTH_SOCK = socket
      if (path !== undefined) process.env.PATH = path
      rmSync(root, { recursive: true, force: true })
    }
    for (const { name, places, question, answer } of asked.values()) record(name, { places, ...question }, answer)
    kept()
    const files = JSON.stringify(FILES, null, 2) + '\n'
    if (process.env.ALTHAR_WRITE_VECTORS === '1') writeFileSync(file('registryFiles.json'), files)
    assert.strictEqual(readFileSync(file('registryFiles.json'), 'utf8'), files, 'the files the cases read')
  })
})
