import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { describe, it } from '@effect/vitest'

import { bundledProblem, claudeFits, claudeProgram, codexFits, codexProgram } from '../../src/programs/bundledPrograms'
import { locate, namesOf, programName, quoted, usualDirs } from '../../src/programs/installs'
import { majorOf, versionIn } from '../../src/programs/version'
import { acpBlocker, registryCommand, registryIn } from '../../src/registry/catalog'

/*
 * Finding an agent's program, whether an adapter can drive it, and the public registry read, for the Rust to answer the
 * same (apps/runtime/crates/agents/tests/agents/vectors/programs.rs).
 */

const FILE = new URL('../../../../apps/runtime/crates/agents/tests/vectors/programs.json', import.meta.url)

const SYSTEMS = ['darwin', 'linux', 'win32'] as const
const ENVS: ReadonlyArray<Readonly<Record<string, string>>> = [
  {},
  { PATH: '/usr/bin::/opt/x/bin', APPDATA: 'C:\\Users\\a\\AppData\\Roaming' },
  { Path: 'C:\\tools;;D:\\my tools\\', PATHEXT: '.EXE;.Cmd;;.COM' },
  { PATH: '' },
]

/** Packages as a package manager lays them out, or leaves them. */
const CLAUDE = 'node_modules/@agentclientprotocol/claude-agent-acp'
const CLAUDE_SDK = `${CLAUDE}/node_modules/@anthropic-ai/claude-agent-sdk`
const CODEX = 'node_modules/@agentclientprotocol/codex-acp'
const claude = (files: Readonly<Record<string, string>> = {}) => ({
  [`${CLAUDE}/package.json`]: '{"name":"@agentclientprotocol/claude-agent-acp"}',
  [`${CLAUDE_SDK}/package.json`]:
    '{"name":"@anthropic-ai/claude-agent-sdk","version":"0.3.355","claudeCodeVersion":"2.1.355","main":"sdk.mjs"}',
  [`${CLAUDE_SDK}/sdk.mjs`]: '',
  ...files,
})
const codex = (files: Readonly<Record<string, string>> = {}, range = '^0.180.0') => ({
  [`${CODEX}/package.json`]: `{"dependencies":{"@openai/codex":"${range}"}}`,
  'node_modules/@openai/codex/package.json': '{"name":"@openai/codex","version":"0.180.0"}',
  ...files,
})
const nested = (suffix: string) => `${CLAUDE_SDK}/node_modules/@anthropic-ai/claude-agent-sdk-${suffix}`
const hoisted = (suffix: string) => `node_modules/@anthropic-ai/claude-agent-sdk-${suffix}`
const TARGET = 'vendor/x86_64-unknown-linux-musl/bin/codex'

const TREES: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  nothing: { 'x.txt': '' },
  'no build for this computer': { ...claude(), ...codex() },
  'the build its adapter needs': {
    ...claude({ [`${nested('linux-x64')}/package.json`]: '{"version":"0.3.355"}', [`${nested('linux-x64')}/claude`]: '' }),
    ...codex({
      'node_modules/@openai/codex-linux-x64/package.json': '{"version":"0.180.0-linux-x64"}',
      [`node_modules/@openai/codex-linux-x64/${TARGET}`]: '',
    }),
  },
  'an older one further up': {
    ...claude({ [`${hoisted('linux-x64')}/package.json`]: '{"version":"0.3.326"}', [`${hoisted('linux-x64')}/claude`]: '' }),
    ...codex({
      'node_modules/@openai/codex-linux-x64/package.json': '{"version":"0.171.0-linux-x64"}',
      [`node_modules/@openai/codex-linux-x64/${TARGET}`]: '',
    }),
  },
  'a build with no program yet, and the other C library’s': claude({
    [`${nested('linux-x64')}/package.json`]: '{"version":"0.3.355"}',
    [`${nested('linux-x64-musl')}/package.json`]: '{"version":"0.3.355"}',
    [`${nested('linux-x64-musl')}/claude`]: '',
  }),
  'a build that says no version': claude({ [`${nested('linux-x64')}/package.json`]: '{}', [`${nested('linux-x64')}/claude`]: '' }),
  'a build that isn’t a release': claude({
    [`${nested('linux-x64')}/package.json`]: '{"version":"next"}',
    [`${nested('linux-x64')}/claude`]: '',
  }),
  'an SDK that says no version': { ...claude(), [`${CLAUDE_SDK}/package.json`]: '{"main":"sdk.mjs"}' },
  'an adapter alone': { [`${CLAUDE}/package.json`]: '{}', [`${CODEX}/package.json`]: '{}' },
}

const RANGES = ['^0.180.0', '0.180.2', '~0.180.0', '^1.2.3', 'v1.2.3', 'latest', '>=0.180.0']
/** Copies of the person's own, by where each is and what stands beside it. */
const COPIES: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  'home/.local/share/claude/versions/2.1.355': { 'home/.local/share/claude/versions/2.1.355': '' },
  'claude/versions/2.1.354/claude': { 'claude/versions/2.1.354/claude': '' },
  'claude/versions/2.2.0/claude': { 'claude/versions/2.2.0/claude': '' },
  'claude/versions/3.0.0/claude': { 'claude/versions/3.0.0/claude': '' },
  'other/versions/2.2.0/claude': { 'other/versions/2.2.0/claude': '' },
  'Caskroom/claude-code/2.1.400/claude': { 'Caskroom/claude-code/2.1.400/claude': '' },
  'Cellar/codex/0.180.1/bin/codex': { 'Cellar/codex/0.180.1/bin/codex': '' },
  'Cellar/codex/0.181.0/bin/codex': { 'Cellar/codex/0.181.0/bin/codex': '' },
  'Cellar/codex/1.2.4/bin/codex': { 'Cellar/codex/1.2.4/bin/codex': '' },
  'npm/a/cli.js': { 'npm/a/cli.js': '', 'npm/package.json': '{"name":"@anthropic-ai/claude-code","version":"2.1.356"}' },
  'npm/b/bin/codex': {
    'npm/b/bin/codex': '',
    'npm/b/package.json': '{"name":"@openai/codex-linux-x64","version":"0.180.3-linux-x64"}',
  },
  'npm/c/bin/codex': { 'npm/c/bin/codex': '', 'npm/c/package.json': '{"name":"@openai/codexes","version":"0.180.3"}' },
  'deep/1/2/3/4/5/6/codex': { 'deep/1/2/3/4/5/6/codex': '', 'deep/package.json': '{"name":"@openai/codex","version":"0.180.3"}' },
  'nowhere/codex': {},
}

const MANIFEST = { id: 'one', name: 'One', version: '1.2.3', distribution: {} }
const REGISTRIES: Readonly<Record<string, unknown>> = {
  list: [MANIFEST],
  object: {
    version: 1,
    agents: [{ ...MANIFEST, extra: true, distribution: { npx: { package: '@a/one@1.2.3', args: ['acp'], env: { A: 'b' }, more: 1 } } }],
  },
  uvx: [{ ...MANIFEST, distribution: { uvx: { package: 'one==1.2.3' } } }],
  'uvx by @': [{ ...MANIFEST, distribution: { uvx: { package: 'one@1.2.3', args: ['x'] } } }],
  binary: [
    {
      ...MANIFEST,
      description: 'd',
      repository: 'https://example.com/a',
      website: 'https://example.com',
      distribution: {
        binary: {
          'linux-x86_64': { cmd: './dist/one', args: ['--acp'] },
          'darwin-aarch64': { cmd: 'one' },
          'windows-x86_64': { cmd: 'bin\\one.exe', env: { A: '1' } },
        },
      },
    },
  ],
  'an executable that is no name': [{ ...MANIFEST, distribution: { binary: { 'linux-x86_64': { cmd: './-rf' } } } }],
  'a package of another version': [{ ...MANIFEST, distribution: { npx: { package: 'one@1.2.4' } } }],
  'a package of no version': [{ ...MANIFEST, distribution: { npx: { package: 'one@latest' } } }],
  'uvx of another version': [{ ...MANIFEST, distribution: { uvx: { package: 'one==1.2' } } }],
  twice: [MANIFEST, MANIFEST],
  'no agents': {},
  'a text': 'agents',
  'an id of another shape': [{ ...MANIFEST, id: 'One' }],
  'an empty name': [{ ...MANIFEST, name: '' }],
  'a site without TLS': [{ ...MANIFEST, website: 'http://example.com' }],
  'a variable that is no name': [{ ...MANIFEST, distribution: { npx: { package: 'one@1.2.3', env: { 'A-B': '1' } } } }],
  'no distribution': [{ id: 'one', name: 'One', version: '1' }],
  'too many': Array.from({ length: 1001 }, (_, index) => ({ ...MANIFEST, id: `a${index}` })),
}

const answered = <A>(make: () => A): A | { readonly error: string } => {
  try {
    return make()
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error)
    return { error: /^The (?:agent )?registry/.test(message) ? message : 'shape' }
  }
}

describe('finding an agent’s program', () => {
  it('is what the vectors say', () => {
    const { vector, kept } = vectors(FILE)
    for (const system of SYSTEMS)
      for (const [index, env] of ENVS.entries()) {
        const on = { system, env }
        const said = `${system}, environment ${index}`
        vector(
          `${said}, names`,
          { what: 'names', ...on, command: 'code' },
          {
            names: namesOf('code', system, env),
            scripts: namesOf('code', system, env, true),
            program: programName('code', system),
            dirs: usualDirs(system, system === 'win32' ? 'C:\\Users\\a' : '/home/a', env),
          },
        )
        const home = system === 'win32' ? 'C:\\Users\\a' : '/home/a'
        const dirs = usualDirs(system, home, env)
        const [downloaded, bundled] = ['/kept/code', '/app/code']
        const theirs = [...(env.PATH ?? env.Path ?? '').split(system === 'win32' ? ';' : ':'), dirs[3] ?? '']
          .filter((dir) => dir !== '')
          .flatMap((dir) => namesOf('code', system, env, true).map((name) => (system === 'win32' ? `${dir}\\${name}` : `${dir}/${name}`)))
        for (const there of [[], theirs, ...(theirs.length > 1 ? [theirs.slice(-1)] : []), [downloaded, bundled], [downloaded]])
          for (const unfit of [[], theirs.slice(0, 1)])
            for (const scripts of [false, true])
              vector(
                `${said}, found among ${JSON.stringify(there)}, but for ${unfit.length}, ${scripts}`,
                { what: 'locate', ...on, home, there, unfit, scripts, kept: downloaded, bundled },
                {
                  found: locate(
                    'code',
                    { kept: downloaded, bundled },
                    {
                      platform: system,
                      env,
                      dirs,
                      scripts,
                      isExecutable: (path) => there.includes(path.replace('\\\\', '\\')),
                      fits: (path) => !unfit.includes(path),
                    },
                  ),
                },
              )
      }
    for (const system of SYSTEMS)
      for (const path of ['/usr/bin/code', "/it's/here", 'C:\\a\\b.exe', 'C:\\a b\\c.exe', '', 'é', 'a$b'])
        vector(`${system}, quoted ${path}`, { what: 'quoted', system, path }, quoted(path, system))
    for (const output of [
      '2.1.263 (Claude Code)',
      'codex-cli 0.155.0',
      'x1.2.3.4',
      '7 of 12.5',
      '1.',
      '.5.6',
      '',
      `${'9'.repeat(15)}.1`,
      'v2\n3.4',
    ])
      vector(`version in ${output}`, { what: 'version', output }, { version: versionIn(output), major: majorOf(output) })

    for (const [name, files] of Object.entries(TREES)) {
      const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-programs-')))
      const from = join(root, 'src', 'x.ts')
      const make = (all: Readonly<Record<string, string>>) => {
        for (const [file, text] of Object.entries(all)) {
          mkdirSync(dirname(join(root, file)), { recursive: true })
          writeFileSync(join(root, file), text)
        }
      }
      try {
        make({ 'src/x.ts': '', ...files })
        for (const [platform, arch, musl] of [
          ['linux', 'x64', false],
          ['linux', 'x64', true],
          ['linux', 'arm64', false],
          ['darwin', 'arm64', false],
          ['win32', 'x64', false],
          ['linux', 'riscv64', false],
        ] as const) {
          const own = codexProgram(platform, arch)
          vector(
            `${name}, on ${platform} ${arch}${musl ? ' with musl' : ''}`,
            { what: 'problem', files, system: platform, arch, musl },
            {
              claude: bundledProblem(claudeProgram(platform, arch, musl), from) ?? null,
              codex: own === undefined ? null : (bundledProblem(own, from) ?? null),
            },
          )
        }
      } finally {
        rmSync(root, { recursive: true, force: true })
      }
    }
    for (const [path, files] of Object.entries(COPIES))
      for (const range of RANGES) {
        const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-programs-')))
        try {
          const all = { 'src/x.ts': '', ...claude(), ...codex({}, range), ...files }
          for (const [file, text] of Object.entries(all)) {
            mkdirSync(dirname(join(root, file)), { recursive: true })
            writeFileSync(join(root, file), text)
          }
          const from = join(root, 'src', 'x.ts')
          vector(
            `${path}, for ${range}`,
            { what: 'fits', files: all, path },
            {
              claude: claudeFits(join(root, path), undefined, from),
              codex: codexFits(join(root, path), undefined, from),
            },
          )
        } finally {
          rmSync(root, { recursive: true, force: true })
        }
      }

    for (const [name, input] of Object.entries(REGISTRIES)) {
      const read = answered(() => registryIn(input))
      const all = Array.isArray(read) ? read : []
      vector(
        `the registry, ${name}`,
        { what: 'registry', input: name === 'too many' ? null : input, many: name === 'too many' },
        {
          read: 'error' in read ? read : all.map((one) => one.id),
          commands: SYSTEMS.map((system) =>
            all.slice(0, 1).map((one) => answered(() => registryCommand(one, system, system === 'darwin' ? 'arm64' : 'x64'))),
          ),
        },
      )
    }
    for (const [command, args, registryId] of [
      ['droid', [], null],
      ['C:\\bin\\DROID.CMD', [], null],
      ['/usr/bin/auggie', [], null],
      ['devin.exe', [], null],
      ['fine', ['droid'], null],
      ['npx', ['--yes', 'droid@1.2.3'], null],
      ['bunx', ['@augmentcode/auggie'], null],
      ['uvx', ['devin==2'], null],
      ['npx', ['droids'], null],
      ['fine', [], 'devin'],
      ['fine', [], 'goose'],
    ] as const)
      vector(
        `blocked, ${command} ${args.join(' ')} ${registryId}`,
        { what: 'blocked', command, args, registryId },
        acpBlocker({ command, args, registryId }) ?? null,
      )
    kept()
  })
})
