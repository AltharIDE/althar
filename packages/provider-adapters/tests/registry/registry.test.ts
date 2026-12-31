import { spawnSync } from 'node:child_process'
import { existsSync } from 'node:fs'

import { assert, describe, it } from '@effect/vitest'

import { programName } from '../../src/programs/installs'
import {
  agents,
  agyBrowser,
  agyServer,
  BWRAP_TRY,
  claudeSandboxStarts,
  type Contained,
  probeClaudeSandbox,
  type SandboxPlace,
  sandboxStartsIn,
  sandboxProbed,
} from '../../src/registry/registry'
import { CLI_SIGN_INS, SANDBOX_SECRETS, SECRET_PLACES, secretReadRules } from '../../src/registry/secrets'

describe('the agent registry', () => {
  it('ships every bundled adapter where it says', () => {
    for (const agent of Object.values(agents).filter((entry) => entry.source === 'bundled' && entry.native === undefined)) {
      const spec = agent.launch('/usr/bin/node')
      assert.strictEqual(spec.command, '/usr/bin/node')
      assert.isTrue(existsSync(spec.args[0] ?? ''), `${agent.id}: ${spec.args[0]}`)
    }
  })

  it('never starts an agent in a mode that skips asking', () => {
    for (const agent of Object.values(agents)) {
      // One with no mode asks by what its session's meta holds it to, and has none for reading either.
      if (agent.modes.ask === null) {
        assert.isDefined(agent.sessionMeta, agent.id)
        assert.isNull(agent.modes.reader, agent.id)
        continue
      }
      for (const mode of [agent.modes.ask, agent.modes.reader])
        assert.notMatch(mode ?? '', /bypass|full-access|yolo|autopilot|auto-approve|accept-edits|\bauto\b/i, agent.id)
      // codex-acp's `agent` mode answers its own requests with an automatic reviewer.
      assert.notStrictEqual(`${agent.id}:${agent.modes.ask}`, 'codex:agent')
      assert.notStrictEqual(agent.modes.ask, agent.modes.readOnly)
    }
  })

  it('keeps off, for every session, what would have the later agents approve without asking', () => {
    const { copilot, junie, grok } = agents
    assert.deepStrictEqual(copilot.options.held, { allow_all: 'off' })
    assert.deepStrictEqual(junie.options.held, { brave_mode: 'off' })
    assert.deepStrictEqual(grok.sessionMeta?.(), { yoloMode: false, autoMode: false })
    assert.deepStrictEqual(grok.sessionMeta?.('reader'), { yoloMode: false, autoMode: false })
    assert.includeMembers([...agents['qwen-code'].launch('/usr/bin/node').args], ['--approval-mode', 'default'])
    // Claude Code writes no auto memory into the person's own ~/.claude/projects/<checkout>/memory.
    assert.deepInclude(agents['claude-code'].launch('/usr/bin/node').env ?? {}, { CLAUDE_CODE_DISABLE_AUTO_MEMORY: '1' })
    assert.deepInclude(agents['mistral-vibe'].launch('/usr/bin/node').env ?? {}, {
      VIBE_DEFAULT_AGENT: 'ask',
      VIBE_BYPASS_TOOL_PERMISSIONS: 'false',
      VIBE_SMART_APPROVE_DEFAULT: 'false',
    })
    assert.deepInclude(copilot.launch('/usr/bin/node').env ?? {}, { COPILOT_DISABLE_LOGIN_SHELL_ENV: '1' })
    // A GHE.com tenant's Copilot is named by GH_HOST, which crosses the allowlist to it.
    assert.include(copilot.launch('/usr/bin/node').inheritEnv ?? [], 'GH_HOST')
    assert.include(copilot.launch('/usr/bin/node').inheritEnv ?? [], 'COPILOT_GH_HOST')
    assert.deepInclude(junie.launch('/usr/bin/node').env ?? {}, { JUNIE_CONFIG_DEFAULT_LOCATIONS: 'false' })
    // Node's fetch takes the proxy a Claude Code sandbox names, so a Node tool's download reaches a host it allows.
    assert.deepInclude(agents['claude-code'].launch('/usr/bin/node').env ?? {}, { NODE_USE_ENV_PROXY: '1' })
    // Antigravity's mode is held where it asks, as its others approve without asking.
    assert.deepStrictEqual(agents.antigravity.options.held, { mode: 'default' })
    // None is launched with a flag that approves.
    for (const agent of [copilot, junie, grok, agents.kimi, agents['mistral-vibe'], agents['qwen-code'], agents.antigravity])
      for (const arg of agent.launch('/usr/bin/node').args)
        assert.notMatch(arg, /allow|yolo|autopilot|brave|approve|skip-permissions/i, agent.id)
  })

  it('sends the later agents only Althar’s own commands, as one of theirs turns their asking off', () => {
    for (const id of ['copilot', 'junie', 'grok', 'kimi', 'mistral-vibe', 'qwen-code', 'antigravity'] as const)
      assert.strictEqual(agents[id].commands, 'althar', id)
    for (const id of ['claude-code', 'codex', 'opencode'] as const) assert.isUndefined(agents[id].commands, id)
  })

  it('gives one account to an agent whose sign-in isn’t its folder’s own', () => {
    const one = Object.values(agents)
      .filter((agent) => agent.home.accounts === 'one')
      .map((agent) => agent.id)
    assert.deepStrictEqual(one, ['copilot', 'junie', 'mistral-vibe'])
  })

  it('leads no review of a pull request, and judges no permission, on an agent its session can’t hold to reading', () => {
    for (const id of ['copilot', 'junie', 'grok', 'kimi', 'mistral-vibe', 'qwen-code', 'antigravity'] as const) {
      assert.isUndefined(agents[id].reviewing, id)
      assert.isUndefined(agents[id].permissionJudge, id)
    }
  })

  it('switches off each agent’s own helpers in the background at its launch, and says where it can’t (ADR-087)', () => {
    const env = (id: keyof typeof agents) => agents[id].launch('/usr/bin/node').env ?? {}
    assert.strictEqual(env('claude-code').CLAUDE_CODE_DISABLE_BACKGROUND_TASKS, '1')
    assert.strictEqual(env('opencode').OPENCODE_EXPERIMENTAL_BACKGROUND_SUBAGENTS, 'false')
    assert.strictEqual(env('grok').GROK_SUBAGENTS, '0')
    assert.strictEqual(env('mistral-vibe').VIBE_ENABLE_SUBAGENTS, 'false')
    assert.deepStrictEqual((agents.copilot.launch('/usr/bin/node').args ?? []).slice(-2), ['--excluded-tools', 'task'])
    const codex = JSON.parse(agents.codex.sessionEnv?.({}, {}).CODEX_CONFIG ?? '{}') as Record<string, unknown>
    assert.strictEqual(codex['features.multi_agent'], false)
    assert.deepStrictEqual(agents.antigravity.sessionMeta?.(), { agy: { disabledTools: ['start_subagent'] } })
    // Each says what it switches off and what it keeps; those it can't switch off say so.
    for (const agent of Object.values(agents)) assert.isNotEmpty(agent.ownHelpers.how)
    assert.deepStrictEqual(
      Object.values(agents)
        .filter((agent) => !agent.ownHelpers.off)
        .map((agent) => agent.id)
        .toSorted(),
      ['junie', 'kimi', 'qwen-code'],
    )
  })

  it('runs Antigravity’s server as Google’s registry launches it, its sign-in its home’s own, with no browser and a temporary folder of its own', () => {
    const spec = agents.antigravity.launch('/usr/bin/node')
    assert.strictEqual(spec.command, agyServer())
    assert.deepStrictEqual(spec.args, process.platform === 'linux' ? ['--uid='] : [])
    assert.deepStrictEqual(spec.env, { AGY_ACP_FORCE_FILE_STORAGE: '1', PYTHONUNBUFFERED: '1', BROWSER: agyBrowser() })
    assert.isTrue(spec.privateTemp)
    // Every role in the mode that asks, and what it asks the person never answered by the rules.
    assert.deepStrictEqual(agents.antigravity.modes, { ask: 'default', readOnly: null, reader: 'default' })
    assert.strictEqual(agents.antigravity.permissions.questions, 'interaction_')
    for (const agent of Object.values(agents).filter((entry) => entry.id !== 'antigravity')) assert.isUndefined(agent.permissions.questions)
  })

  it('downloads Antigravity’s server only from Google, at one version, each archive and both its programs pinned, Windows’ too', () => {
    const download = agents.antigravity.cli?.download
    if (download === undefined || !('version' in download) || 'npm' in download) return assert.fail('Antigravity has a pinned download')
    assert.strictEqual(download.version, '1.3.0')
    assert.deepStrictEqual(Object.keys(download.assets).sort(), [
      'darwin-arm64',
      'darwin-x64',
      'linux-arm64',
      'linux-x64',
      'win32-arm64',
      'win32-x64',
    ])
    for (const [platform, asset] of Object.entries(download.assets)) {
      const windows = platform.startsWith('win32')
      assert.match(
        asset.url,
        /^https:\/\/dl\.google\.com\/agy-extensions\/releases\/(macos|linux|windows)\/agy-acp-server-1\.3\.0-/,
        platform,
      )
      assert.match(asset.sha256, /^[0-9a-f]{64}$/, platform)
      // The server under the name the registry runs, on Windows an `.exe`, and its harness beside it.
      const server = programName(agyServer(windows ? 'win32' : 'linux'), windows ? 'win32' : 'linux')
      assert.deepStrictEqual(
        Object.keys(asset.files).sort(),
        [server, programName('localharness_external', windows ? 'win32' : 'linux')],
        platform,
      )
      for (const sha256 of Object.values(asset.files)) assert.match(sha256, /^[0-9a-f]{64}$/, platform)
    }
    // As Google's Windows zip was measured: the zip and both programs in it.
    assert.deepStrictEqual(download.assets['win32-x64'], {
      url: 'https://dl.google.com/agy-extensions/releases/windows/agy-acp-server-1.3.0-windows-x86_64.zip',
      sha256: '65215e0688681fa3116e048a9eab27ef53af1bbd6f3da3f1c52bd4911d8b17f9',
      files: {
        'agy_acp_server.exe': 'bc86a76bfe422a58aed70300fdab65457c7439b9fcb7d3f6c314ea6f79601fa3',
        'localharness_external.exe': 'b200d5e01725784b45f99ee532b0da22f5fb43f01b16ecd69f225bf1ddf36557',
      },
    })
    assert.notInclude(agents.antigravity.knownGaps.join(' '), 'Windows')
  })

  it('runs Antigravity’s server by the name Windows’ download gives it, and opens no browser of its own there either', () => {
    assert.strictEqual(agyServer('win32'), 'agy_acp_server')
    assert.strictEqual(agyServer('darwin'), 'agy_acp_server.par')
    assert.strictEqual(agyServer('linux'), 'agy_acp_server.par')
    assert.strictEqual(agents.antigravity.cli?.name, agyServer())
    assert.strictEqual(agents.antigravity.launch('').command, agyServer())
    assert.strictEqual(agents.antigravity.launch('').env?.BROWSER, agyBrowser())
    assert.strictEqual(agyBrowser('darwin'), 'true')
    // Python's webbrowser splits a command with a %s in it into the command and the address.
    assert.strictEqual(agyBrowser('win32'), 'cmd /d /c exit 0 %s')
  })

  // What Python's webbrowser would run on Windows, an address with its `&`s in it: it ends at once and succeeds.
  it.runIf(process.platform === 'win32')('ends Windows’ browser command at once, successfully, whatever the address', () => {
    const [command = '', ...args] = agyBrowser('win32').split(' ')
    const url = 'https://accounts.google.com/o/oauth2/auth?client_id=x&redirect_uri=http%3A%2F%2Flocalhost%3A1&scope=a+b&state=%PATH%'
    const ran = spawnSync(
      command,
      args.map((arg) => arg.replace('%s', url)),
      { encoding: 'utf8', windowsHide: true },
    )
    assert.strictEqual(ran.status, 0, ran.stderr)
    assert.strictEqual(ran.stdout, '')
  })

  it('makes OpenCode ask, whatever its own config says, for its built-in agents too', () => {
    const spec = agents.opencode.launch('/usr/bin/node')
    assert.deepStrictEqual([spec.command, ...spec.args], ['opencode', 'acp'])
    const asks = { edit: 'ask', bash: 'ask', webfetch: 'ask' }
    assert.deepStrictEqual(JSON.parse(spec.env?.OPENCODE_CONFIG_CONTENT ?? '{}'), {
      permission: asks,
      agent: { build: { permission: asks }, plan: { permission: asks } },
      experimental: { continue_loop_on_deny: true, location_idle_timeout: false },
    })
  })

  it('loads Althar-chosen skills into a Claude Code lead as a local plugin for the session, and nowhere else', () => {
    type Meta = { claudeCode: { options: { plugins?: Array<{ type: string; path: string }>; allowDangerouslySkipPermissions: boolean } } }
    const without = agents['claude-code'].sessionMeta?.('lead', {}) as Meta
    assert.isUndefined(without.claudeCode.options.plugins)
    const lead = agents['claude-code'].sessionMeta?.('lead', { skills: '/data/skills/runs/r1/claude-code/plugin' }) as Meta
    assert.deepStrictEqual(lead.claudeCode.options.plugins, [{ type: 'local', path: '/data/skills/runs/r1/claude-code/plugin' }])
    assert.isFalse(lead.claudeCode.options.allowDangerouslySkipPermissions)
    // A reader (and so a review's lead) is given none, even if one is passed.
    const reader = agents['claude-code'].sessionMeta?.('reader', { skills: '/x', untrusted: true }) as Meta
    assert.deepStrictEqual(reader.claudeCode.options.plugins, [{ type: 'local', path: '/x' }])
  })

  it('says how each agent is given the run’s skills: Claude Code in its session, Codex as an added directory, OpenCode in its config, the rest none', () => {
    // Every agent says, so one added is named here, with how it is given them or that it is given none.
    assert.deepStrictEqual(
      Object.fromEntries(
        Object.values(agents).map((agent) => [agent.id, agent.skills === null ? 'none' : [agent.skills.layout, agent.skills.via.kind]]),
      ),
      {
        'claude-code': ['claude-plugin', 'meta'],
        codex: ['agents', 'directory'],
        opencode: ['plain', 'env'],
        'copilot-direct': ['plain', 'env'],
        copilot: 'none',
        junie: 'none',
        grok: 'none',
        kimi: 'none',
        'mistral-vibe': 'none',
        'qwen-code': 'none',
        antigravity: 'none',
      },
    )
    const via = agents.opencode.skills?.via
    assert.strictEqual(via?.kind, 'env')
    if (via?.kind !== 'env') return
    const own = agents.opencode.launch('/usr/bin/node').env ?? {}
    const config = JSON.parse(via.env('/data/skills/runs/r1/opencode', own).OPENCODE_CONFIG_CONTENT ?? '{}')
    // Its asks are kept: the skills folder is added to them, not put in their place.
    assert.deepStrictEqual(config, {
      ...JSON.parse(own.OPENCODE_CONFIG_CONTENT ?? '{}'),
      skills: { paths: ['/data/skills/runs/r1/opencode'] },
    })
  })

  it('makes Claude Code ask, and keeps bypass mode out of reach', () => {
    const meta = agents['claude-code'].sessionMeta?.() as {
      claudeCode: { options: { allowDangerouslySkipPermissions: boolean; settings: { permissions: { ask: Array<string> } } } }
    }
    assert.isFalse(meta.claudeCode.options.allowDangerouslySkipPermissions)
    assert.isTrue((meta.claudeCode.options as unknown as { strictMcpConfig: boolean }).strictMcpConfig)
    assert.isTrue((meta.claudeCode.options.settings as unknown as { sandbox: { enabled: boolean } }).sandbox.enabled)
    assert.includeMembers(meta.claudeCode.options.settings.permissions.ask, ['Bash', 'Edit', 'Write'])
  })

  it('denies every Claude Code session reading where the person keeps keys and sign-ins', () => {
    type Meta = { claudeCode: { options: { settings: { permissions: { deny?: Array<string> } } } } }
    const metaOf = agents['claude-code'].sessionMeta
    if (metaOf === undefined) return assert.fail('Claude Code has session options')
    for (const [role, options] of [
      ['lead', {}],
      ['reader', {}],
      ['reader', { offline: true }],
      ['reader', { untrusted: true }],
    ] as const) {
      const deny = (metaOf(role, options) as Meta).claudeCode.options.settings.permissions.deny ?? []
      assert.includeMembers(deny, ['Read(~/.ssh/**)', 'Read(~/.aws/**)', 'Read(~/.npmrc)'], role)
      assert.includeMembers(deny, secretReadRules() as Array<string>, role)
    }
    assert.lengthOf(secretReadRules(), SANDBOX_SECRETS.length * 2)
  })

  it('lets gh and glab read their own folders in a session’s sandbox, so commands carry the person’s sign-in', () => {
    type Meta = { claudeCode: { options: { settings: { permissions: { deny?: Array<string> } } } } }
    const metaOf = agents['claude-code'].sessionMeta
    if (metaOf === undefined) return assert.fail('Claude Code has session options')
    const deny = (metaOf('lead', {}) as Meta).claudeCode.options.settings.permissions.deny ?? []
    // Claude Code's sandbox denies its commands what its Read rules deny: gh failed on `open …/config.yml` while these were.
    for (const place of CLI_SIGN_INS) {
      assert.notInclude(deny, `Read(~/${place})`)
      assert.notInclude(deny, `Read(~/${place}/**)`)
    }
    assert.includeMembers([...CLI_SIGN_INS], ['.config/gh', '.config/glab-cli'])
    // They stay secret places, so a command or read that names one is still refused by Althar's rules.
    assert.includeMembers([...SECRET_PLACES], [...CLI_SIGN_INS])
    assert.deepStrictEqual([...SANDBOX_SECRETS, ...CLI_SIGN_INS].toSorted(), [...SECRET_PLACES].toSorted())
  })

  it('lets a Claude Code lead listen on localhost and reach any host in its sandbox, with only the SSH agent’s socket, and a reader neither', () => {
    type Sandbox = {
      network?: { allowLocalBinding?: boolean; allowAllUnixSockets?: boolean; allowUnixSockets?: string[]; allowedDomains?: string[] }
    }
    const sandboxOf = (role?: 'reader') =>
      (agents['claude-code'].sessionMeta?.(role) as { claudeCode: { options: { settings: { sandbox: Sandbox } } } }).claudeCode.options
        .settings.sandbox
    const network = sandboxOf().network
    assert.isTrue(network?.allowLocalBinding)
    assert.deepStrictEqual(network?.allowedDomains, ['*'])
    // Never every socket: a blanket allowance would let Docker's or the session bus's socket out of the sandbox.
    assert.isUndefined(network?.allowAllUnixSockets)
    assert.deepStrictEqual(network?.allowUnixSockets, process.env.SSH_AUTH_SOCK ? [process.env.SSH_AUTH_SOCK] : undefined)
    assert.isUndefined(sandboxOf('reader').network)
  })

  it('runs a Claude Code lead’s known commands outside its sandbox, and lets it reach the known hosts, and a reader neither', () => {
    type Sandbox = {
      autoAllowBashIfSandboxed: boolean
      allowUnsandboxedCommands: boolean
      excludedCommands?: Array<string>
      network?: {
        allowLocalBinding?: boolean
        allowAllUnixSockets?: boolean
        allowUnixSockets?: Array<string>
        allowedDomains?: Array<string>
        deniedDomains?: string[]
      }
      filesystem?: { allowWrite?: Array<string> }
    }
    const metaOf = agents['claude-code'].sessionMeta
    if (metaOf === undefined) return assert.fail('Claude Code has session options')
    const sandboxOf = (role: 'lead' | 'reader', options?: Parameters<typeof metaOf>[1]) =>
      (metaOf(role, options) as { claudeCode: { options: { settings: { sandbox: Sandbox; permissions: { ask: Array<string> } } } } })
        .claudeCode.options.settings
    const upFront = { commands: ['bunx playwright', 'bun run test:e2e', 'env -i'], hosts: ['github.com', 'registry.npmjs.org'] }
    const lead = sandboxOf('lead', { sandbox: upFront })
    // Each by the whole command and by how it starts, as Claude Code's settings take them.
    assert.deepStrictEqual(lead.sandbox.excludedCommands, [
      'bunx playwright',
      'bunx playwright *',
      'bun run test:e2e',
      'bun run test:e2e *',
      'env -i',
      'env -i *',
    ])
    assert.deepInclude(lead.sandbox.network, { allowLocalBinding: true, allowedDomains: ['*'] })
    assert.isUndefined(lead.sandbox.network?.allowAllUnixSockets)
    assert.deepStrictEqual(
      sandboxOf('lead', { sandbox: { ...upFront, deniedHosts: ['private.example.com', '*.internal.example.com'] } }).sandbox.network
        ?.deniedDomains,
      ['private.example.com', '*.internal.example.com'],
    )
    // Without caches given, it writes nowhere beyond its folder.
    assert.isUndefined(lead.sandbox.filesystem)
    // The tools' caches it writes to, but never where keys and sign-ins are kept, nor anything not from the home folder.
    const writes = [
      '~/.bun/install/cache',
      '~/Library/Caches/ms-playwright',
      '~/.ssh',
      '~/.config/gh/hosts.yml',
      '~/.config',
      '/etc',
      '~/../x',
    ]
    assert.deepStrictEqual(sandboxOf('lead', { sandbox: { ...upFront, writes } }).sandbox.filesystem, {
      allowWrite: ['~/.bun/install/cache', '~/Library/Caches/ms-playwright'],
    })
    // Every command asks Althar, so a visible irreversible act still asks the person and nothing else does.
    assert.include(lead.permissions.ask, 'Bash')
    assert.isFalse(lead.sandbox.autoAllowBashIfSandboxed)
    // Without known commands or hosts, the settings say nothing of them.
    const plain = sandboxOf('lead', { sandbox: { commands: [], hosts: [] } }).sandbox
    assert.isUndefined(plain.excludedCommands)
    assert.deepInclude(plain.network, { allowLocalBinding: true, allowedDomains: ['*'] })
    // A reader is given neither, whatever it is passed.
    const reader = sandboxOf('reader', { sandbox: upFront }).sandbox
    assert.isUndefined(reader.excludedCommands)
    assert.isUndefined(reader.network)
    // Only Claude Code takes them: Codex and OpenCode have nowhere to put them, and the rest aren't known to.
    assert.deepStrictEqual(
      Object.values(agents)
        .filter((agent) => agent.upFront === true)
        .map((agent) => agent.id),
      ['claude-code'],
    )
    assert.isUndefined(agents.codex.sessionMeta)
    assert.isUndefined(agents.opencode.sessionMeta)
  })

  it('makes Claude Code a reader: its edits denied, and every command asking', () => {
    const meta = agents['claude-code'].sessionMeta?.('reader') as {
      claudeCode: {
        options: {
          settings: { permissions: { deny: Array<string>; ask: Array<string> }; sandbox: { autoAllowBashIfSandboxed: boolean } }
        }
      }
    }
    assert.includeMembers(meta.claudeCode.options.settings.permissions.deny, ['Edit', 'Write'])
    assert.includeMembers(meta.claudeCode.options.settings.permissions.ask, ['Bash'])
    assert.isFalse(meta.claudeCode.options.settings.sandbox.autoAllowBashIfSandboxed)
  })

  it('makes an offline Claude Code reader deny its web tools, and still ask for every command', () => {
    type Meta = { claudeCode: { options: { settings: { permissions: { deny?: Array<string>; ask: Array<string> } } } } }
    const metaOf = agents['claude-code'].sessionMeta
    if (metaOf === undefined) return assert.fail('Claude Code has session options')
    const permissionsOf = (role: 'lead' | 'reader', options?: { offline?: boolean }) =>
      (metaOf(role, options) as Meta).claudeCode.options.settings.permissions
    const offline = permissionsOf('reader', { offline: true })
    assert.includeMembers(offline.deny ?? [], ['Edit', 'Write', 'WebFetch', 'WebSearch'])
    assert.deepStrictEqual(offline.ask, ['Bash'])
    // A reader with the network keeps asking for its fetches, which Althar's reader rules allow.
    assert.notInclude(permissionsOf('reader').deny ?? [], 'WebFetch')
    assert.include(permissionsOf('reader', { offline: false }).ask, 'WebFetch')
    // A lead is never offline this way: the option is a reader's.
    assert.include(permissionsOf('lead', { offline: true }).ask, 'WebFetch')
  })

  it('makes Claude Code a review’s lead with no settings file and no hooks, keeping its reader rules and sandbox', () => {
    type Options = {
      settingSources?: Array<string>
      settings: {
        disableAllHooks?: boolean
        permissions: { deny: Array<string>; ask: Array<string> }
        sandbox: { enabled: boolean; autoAllowBashIfSandboxed: boolean }
      }
    }
    const metaOf = agents['claude-code'].sessionMeta
    if (metaOf === undefined) return assert.fail('Claude Code has session options')
    const optionsOf = (options?: { offline?: boolean; untrusted?: boolean }) =>
      (metaOf('reader', options) as { claudeCode: { options: Options } }).claudeCode.options
    for (const offline of [false, true]) {
      const untrusted = optionsOf({ untrusted: true, offline })
      // Neither the repository's settings (its hooks, its allow rules) nor the person's own allow rules load.
      assert.deepStrictEqual(untrusted.settingSources, [])
      assert.isTrue(untrusted.settings.disableAllHooks)
      assert.deepStrictEqual(untrusted.settings.permissions, optionsOf({ offline }).settings.permissions)
      assert.deepInclude(untrusted.settings.sandbox, { enabled: true, autoAllowBashIfSandboxed: false })
    }
    // The coordinator and a reviewer read the person's own code, with their settings, as before.
    assert.isUndefined(optionsOf().settingSources)
    assert.isUndefined(optionsOf().settings.disableAllHooks)
  })

  it('holds the coordinator’s Claude Code to its folder: commands run sandboxed, writing only there, with an open network and every command asking', () => {
    type Options = {
      settingSources?: Array<string>
      settings: {
        disableAllHooks?: boolean
        permissions: { deny: Array<string>; ask: Array<string> }
        sandbox: {
          enabled: boolean
          autoAllowBashIfSandboxed: boolean
          allowUnsandboxedCommands: boolean
          failIfUnavailable: boolean
          network?: Record<string, unknown>
          filesystem?: Record<string, unknown>
        }
      }
    }
    const metaOf = agents['claude-code'].sessionMeta
    if (metaOf === undefined) return assert.fail('Claude Code has session options')
    const optionsOf = (options: { contained?: Contained; untrusted?: boolean; offline?: boolean }) =>
      (metaOf('reader', options) as { claudeCode: { options: Options } }).claudeCode.options
    const folder = '/work/meridian/.coordinator'
    const reads = { allowed: [folder, '/work/meridian/.coordinator-mirrors', '/home/dana/.bun'], denied: ['/home/dana', '/work/meridian'] }
    const contained = optionsOf({ contained: { folder, reads } })
    // Only where its sandbox can start: there, failing to start it fails the session rather than running commands without it.
    const starts = claudeSandboxStarts()
    assert.deepInclude(contained.settings.sandbox, {
      enabled: starts,
      autoAllowBashIfSandboxed: false,
      // A read the sandbox cannot run, such as process substitution on macOS, may retry outside against its read-only rules.
      allowUnsandboxedCommands: true,
      failIfUnavailable: starts,
      // It writes only its folder, and reads none of the home folder or the person's checkouts but what it is given back.
      filesystem: { allowWrite: [folder], denyRead: reads.denied, allowRead: reads.allowed },
    })
    assert.deepInclude(contained.settings.sandbox.network, { allowedDomains: ['*'], allowLocalBinding: true })
    assert.isUndefined(contained.settings.sandbox.network?.allowAllUnixSockets)
    // No settings file loads, the person's or the repository's, and no hook runs: none of their allow rules or sandbox exemptions
    // lets a command out, and none of their hooks runs beside it.
    assert.deepStrictEqual(contained.settingSources, [])
    assert.isTrue(contained.settings.disableAllHooks)
    // Its edit tools and the person's keys stay denied (ADR-097); every command asks Althar, so an irreversible one reaches the person.
    assert.includeMembers(contained.settings.permissions.deny, ['Edit', 'Write', 'MultiEdit', 'NotebookEdit', ...secretReadRules()])
    assert.include(contained.settings.permissions.ask, 'Bash')
    assert.notInclude(contained.settings.permissions.ask, 'Edit')
    // A review's lead never gets it, whatever it is passed: it reads a repository it doesn't trust.
    for (const options of [
      { contained: { folder, reads }, untrusted: true },
      { contained: { folder, reads }, untrusted: true, offline: true },
    ]) {
      const held = optionsOf(options)
      assert.include(held.settings.permissions.ask, 'Bash', JSON.stringify(options))
      assert.isFalse(held.settings.sandbox.autoAllowBashIfSandboxed)
    }
  })

  it('says which of Claude Code’s sessions its sandbox holds, and what a held read may retry outside (ADR-071)', async () => {
    // As a session does, once the probe is in.
    await agents['claude-code'].ready?.()
    const holds = agents['claude-code'].holds
    if (holds === undefined) return assert.fail('Claude Code says what its sandbox holds')
    type Sandbox = { failIfUnavailable: boolean }
    const sandboxOf = (role: 'lead' | 'reader', options?: Parameters<typeof holds>[1]) =>
      (agents['claude-code'].sessionMeta?.(role, options) as { claudeCode: { options: { settings: { sandbox: Sandbox } } } }).claudeCode
        .options.settings.sandbox
    const folder = '/work/meridian/.coordinator'
    const contained = { folder, reads: { allowed: [folder], denied: ['/work/meridian'] } }
    if (!claudeSandboxStarts()) {
      // Where it can't start, nothing is held: the rules read every command, and a lead starts without it, as before.
      assert.isUndefined(holds('lead', { sandbox: { commands: ['ps'], hosts: [] } }))
      assert.isUndefined(holds('reader', { contained }))
      assert.isFalse(sandboxOf('lead').failIfUnavailable)
      return
    }
    // A lead: but for what runs outside from the start and what it asks to run outside; and it doesn't start without it.
    assert.deepStrictEqual(holds('lead', { sandbox: { commands: ['ps', 'bunx playwright'], hosts: ['github.com'] } }), {
      outside: ['ps', 'bunx playwright'],
      unsandboxed: true,
    })
    assert.isTrue(sandboxOf('lead').failIfUnavailable)
    // The coordinator, which may retry a read its sandbox cannot run outside, against its read-only rules.
    assert.deepStrictEqual(holds('reader', { contained }), { outside: [], unsandboxed: true })
    // Never a review's lead, nor a reader that isn't held to a folder: the rules read each of their commands.
    assert.isUndefined(holds('reader', { contained, untrusted: true }))
    assert.isUndefined(holds('reader', { contained, offline: true }))
    assert.isUndefined(holds('reader'))
    // Only Claude Code says: Codex asks only to go beyond its sandbox already, and the rest have none Althar holds.
    assert.deepStrictEqual(
      Object.values(agents)
        .filter((agent) => agent.holds !== undefined)
        .map((agent) => agent.id),
      ['claude-code'],
    )
  })

  it('lets Althar’s own Copilot agent lead a review of outside code before it is trusted fully, and the Copilot CLI after', () => {
    assert.isDefined(agents['copilot-direct'].reviewing)
    assert.isUndefined(agents.copilot.reviewing)
    // Every agent that leads one before then; Codex leads a review, and an outside author's once it is trusted fully.
    assert.deepStrictEqual(
      Object.values(agents)
        .filter((agent) => agent.reviewing?.outside === true)
        .map((agent) => agent.id)
        .toSorted(),
      ['claude-code', 'copilot-direct', 'opencode'],
    )
    assert.isDefined(agents.codex.reviewing)
  })

  it('holds every agent that can lead a review as one, Codex included', () => {
    // Any agent leads a review (the person's note of 11 Nov); an outside author's waits for some until it is trusted fully (above).
    for (const id of ['claude-code', 'opencode', 'codex'] as const) assert.isDefined(agents[id].reviewing)
    // Codex's shell network is open; its own sandbox still decides when it asks.
    assert.isTrue(JSON.parse(agents.codex.sessionEnv?.({}, {}).CODEX_CONFIG ?? '{}')['sandbox_workspace_write.network_access'])
  })

  it('loads no settings file and runs no hook in a Claude Code lead that runs untrusted code, as Run safely has it', () => {
    type Meta = { claudeCode: { options: { settingSources?: ReadonlyArray<string>; settings: { disableAllHooks?: boolean } } } }
    const lead = (options?: Parameters<NonNullable<(typeof agents)['claude-code']['sessionMeta']>>[1]) =>
      (agents['claude-code'].sessionMeta?.('lead', options) as Meta).claudeCode.options
    const untrusted = lead({ untrusted: true, offline: true })
    assert.deepStrictEqual(untrusted.settingSources, [])
    assert.isTrue(untrusted.settings.disableAllHooks)
    // A task's own lead is as it was.
    assert.isUndefined(lead().settingSources)
    assert.isUndefined(lead().settings.disableAllHooks)
  })

  it('starts a reader without the settings and hooks of the branch it reads, with the person’s own and its instructions', () => {
    const without = { withoutRepositorySettings: { folders: ['/work/api', '/work/api/apps/web'] } }
    type Options = {
      settingSources?: ReadonlyArray<string>
      additionalDirectories?: ReadonlyArray<string>
      env?: Record<string, string>
      settings: { disableAllHooks?: boolean; permissions: { deny: ReadonlyArray<string> } }
    }
    const reader = (options = {}) =>
      (agents['claude-code'].sessionMeta?.('reader', options) as { claudeCode: { options: Options } }).claudeCode.options
    const held = reader(without)
    assert.deepStrictEqual(held.settingSources, ['user'])
    assert.isUndefined(held.settings.disableAllHooks)
    assert.deepStrictEqual(held.additionalDirectories, ['/work/api', '/work/api/apps/web'])
    assert.strictEqual(held.env?.CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD, '1')
    // Its own rules stay.
    assert.include(held.settings.permissions.deny, 'Edit')
    // Untrusted holds harder: nothing of the person's either, nor the folders' instructions.
    const untrusted = reader({ ...without, untrusted: true })
    assert.deepStrictEqual(untrusted.settingSources, [])
    assert.isUndefined(untrusted.additionalDirectories)

    // Which agents start in a repository so, on a worker too: the rest start a reviewer outside it.
    assert.deepStrictEqual(
      Object.values(agents)
        .filter((agent) => agent.withoutRepositoryOnWorker === true)
        .map((agent) => agent.id)
        .toSorted(),
      ['claude-code', 'copilot-direct'],
    )
  })

  it('turns Codex’s web search and hooks off for a review’s lead, beside the person’s MCP servers switched off', () => {
    const env = agents.codex.reviewing?.env
    if (env === undefined) return assert.fail('Codex has a review environment')
    const own = { CODEX_CONFIG: JSON.stringify({ 'mcp_servers.github.command': 'npx', 'mcp_servers.github.enabled': false }) }
    assert.deepStrictEqual(JSON.parse(env(own).CODEX_CONFIG ?? '{}'), {
      'mcp_servers.github.command': 'npx',
      'mcp_servers.github.enabled': false,
      web_search: 'disabled',
      'features.hooks': false,
    })
    assert.deepStrictEqual(JSON.parse(env({}).CODEX_CONFIG ?? '{}'), { web_search: 'disabled', 'features.hooks': false })
  })

  it('keeps the repository’s config, plugins and language servers out of an OpenCode review’s lead, and asks for its web search', () => {
    const env = agents.opencode.reviewing?.env
    if (env === undefined) return assert.fail('OpenCode has a review environment')
    const asks = { edit: 'ask', bash: 'ask', webfetch: 'ask', websearch: 'ask' }
    const own = {
      OPENCODE_CONFIG_CONTENT: JSON.stringify({
        permission: { edit: 'ask', bash: 'ask', webfetch: 'ask' },
        experimental: { continue_loop_on_deny: true, location_idle_timeout: false },
        mcp: { github: { enabled: false } },
      }),
    }
    const held = env(own)
    assert.strictEqual(held.OPENCODE_DISABLE_PROJECT_CONFIG, '1')
    assert.deepStrictEqual(JSON.parse(held.OPENCODE_CONFIG_CONTENT ?? '{}'), {
      permission: asks,
      agent: { build: { permission: asks }, plan: { permission: asks } },
      experimental: { continue_loop_on_deny: true, location_idle_timeout: false },
      mcp: { github: { enabled: false } },
      lsp: false,
    })
    // Without the person's servers to switch off, from its usual config.
    assert.deepInclude(JSON.parse(env({}).OPENCODE_CONFIG_CONTENT ?? '{}'), { lsp: false, permission: asks })
  })

  it('in a Flatpak, a reader’s commands run without the sandbox and every one asks, as no sandbox can start there', () => {
    const allows = () => {
      const meta = agents['claude-code'].sessionMeta?.('reader') as {
        claudeCode: { options: { settings: { sandbox: { allowUnsandboxedCommands: boolean } } } }
      }
      return meta.claudeCode.options.settings.sandbox.allowUnsandboxedCommands
    }
    const before = process.env.FLATPAK_ID
    try {
      delete process.env.FLATPAK_ID
      assert.isFalse(allows())
      process.env.FLATPAK_ID = 'dev.althar.app'
      assert.isTrue(allows())
    } finally {
      if (before === undefined) delete process.env.FLATPAK_ID
      else process.env.FLATPAK_ID = before
    }
  })

  it('inherits CODEX_PATH and the bus address only in a Flatpak, so a person’s own CODEX_PATH never changes which Codex runs elsewhere', () => {
    const inherits = () => agents.codex.launch('/usr/bin/node').inheritEnv
    const before = process.env.FLATPAK_ID
    try {
      delete process.env.FLATPAK_ID
      assert.deepStrictEqual(inherits(), ['CODEX_HOME'])
      process.env.FLATPAK_ID = 'dev.althar.app'
      assert.deepStrictEqual(inherits(), ['CODEX_HOME', 'CODEX_PATH', 'DBUS_SESSION_BUS_ADDRESS'])
    } finally {
      if (before === undefined) delete process.env.FLATPAK_ID
      else process.env.FLATPAK_ID = before
    }
  })

  it('never gives one option two meanings', () => {
    for (const agent of Object.values(agents)) {
      const { rejectAndContinue, rejectAndStop, allowScopes } = agent.permissions
      const ids = [...rejectAndContinue, ...rejectAndStop, ...Object.keys(allowScopes)]
      assert.strictEqual(new Set(ids).size, ids.length, agent.id)
    }
  })

  it('removes all Claude judge tools and user hooks, separately from reader sessions', () => {
    assert.deepStrictEqual(agents['claude-code'].permissionJudge?.sessionMeta, {
      claudeCode: {
        options: {
          tools: [],
          settingSources: [],
          allowDangerouslySkipPermissions: false,
          strictMcpConfig: true,
          settings: { disableAllHooks: true },
        },
      },
    })
    // Neither provider's read-only mode is proof that it cannot read the rest of the disk.
    assert.isUndefined(agents.codex.permissionJudge)
    assert.isUndefined(agents.opencode.permissionJudge)
  })
})

describe('whether Claude Code’s sandbox can start', () => {
  /** A computer the test makes: its system, its PATH, the files on it, and whether bubblewrap runs there. */
  const computer = (platform: string, files: ReadonlyArray<string>, runs: boolean | 'fails' = true, env: Record<string, string> = {}) => {
    const tried: Array<readonly [string, ReadonlyArray<string>]> = []
    const place: SandboxPlace = {
      platform,
      env: { PATH: '/usr/local/bin:/usr/bin', ...env },
      exists: (path) => files.includes(path),
      run: (command, args) => {
        tried.push([command, args])
        return runs === 'fails' ? Promise.reject(new Error('spawn bwrap EACCES')) : Promise.resolve(runs)
      },
    }
    return { place, tried }
  }

  it('is macOS’s own sandbox there, and none on Windows or in a Flatpak, with nothing started to find out', async () => {
    for (const [platform, files, env, starts] of [
      ['darwin', ['/usr/bin/sandbox-exec'], {}, true],
      ['darwin', [], {}, false],
      ['win32', ['/usr/bin/bwrap', '/usr/bin/socat'], {}, false],
      ['linux', ['/usr/bin/bwrap', '/usr/bin/socat'], { FLATPAK_ID: 'dev.althar.Althar' }, false],
    ] as const) {
      const { place, tried } = computer(platform, files, true, env)
      assert.strictEqual(await sandboxStartsIn(place), starts, platform)
      assert.deepStrictEqual(tried, [])
    }
  })

  it('on Linux, needs bubblewrap and socat on the PATH, and bubblewrap to start a user and network namespace', async () => {
    assert.isFalse(await sandboxStartsIn(computer('linux', ['/usr/bin/bwrap']).place))
    assert.isFalse(await sandboxStartsIn(computer('linux', ['/usr/bin/socat']).place))
    assert.isFalse(await sandboxStartsIn(computer('linux', ['/usr/bin/bwrap', '/usr/bin/socat'], true, { PATH: '' }).place))
    const tried = computer('linux', ['/usr/local/bin/bwrap', '/usr/bin/socat'])
    assert.isTrue(await sandboxStartsIn(tried.place))
    assert.deepStrictEqual(tried.tried, [['bwrap', BWRAP_TRY]])
    // Where unprivileged namespaces are off, or bubblewrap can't run at all, it doesn't start.
    assert.isFalse(await sandboxStartsIn(computer('linux', ['/usr/bin/bwrap', '/usr/bin/socat'], false).place))
    assert.isFalse(await sandboxStartsIn(computer('linux', ['/usr/bin/bwrap', '/usr/bin/socat'], 'fails').place))
  })

  it('is worked out once a launch, off the thread, and every session after reads the same', async () => {
    const starts = await probeClaudeSandbox()
    assert.strictEqual(claudeSandboxStarts(), starts)
    // Once it is in, a session has nothing to wait for: it starts with no pause.
    assert.isUndefined(agents['claude-code'].ready?.())
    assert.isTrue(sandboxProbed())
    // Asked again of another computer, it is the one this launch found.
    assert.strictEqual(await probeClaudeSandbox(computer('linux', [], !starts).place), starts)
    // Only Claude Code's sessions wait for anything first.
    assert.deepStrictEqual(
      Object.values(agents)
        .filter((agent) => agent.ready !== undefined)
        .map((agent) => agent.id),
      ['claude-code'],
    )
  })
})

describe('project web tools', () => {
  type Meta = { claudeCode: { options: { settings: { permissions: { allow?: string[]; ask: string[]; deny: string[] } } } } }
  it('allows Claude search and fetch for implementers and project reviewers, with writes still asking', () => {
    const metaOf = agents['claude-code'].sessionMeta
    if (metaOf === undefined) return assert.fail('Claude Code has session options')
    for (const role of ['lead', 'reader'] as const) {
      const settings = (metaOf(role, { web: true }) as Meta).claudeCode.options.settings
      assert.includeMembers(settings.permissions.allow ?? [], ['WebSearch', 'WebFetch'])
      assert.notInclude(settings.permissions.ask, 'WebFetch')
      assert.include(settings.permissions.ask, 'Bash')
      assert.includeMembers(settings.permissions.deny, secretReadRules() as string[])
      const off = (metaOf(role, { web: false }) as Meta).claudeCode.options.settings
      assert.include(off.permissions.ask, 'WebFetch')
      const offline = (metaOf('reader', { web: true, offline: true }) as Meta).claudeCode.options.settings
      assert.includeMembers(offline.permissions.deny, ['WebSearch', 'WebFetch'])
    }
  })
  it('opens Codex shell networking independently of native web tools, keeping outside reviews offline', () => {
    const own = { CODEX_CONFIG: JSON.stringify({ 'mcp_servers.test.enabled': false }) }
    for (const [options, search] of [
      [{ web: true }, 'live'],
      [{ web: false }, 'disabled'],
      [{ web: true, offline: true }, 'disabled'],
    ] as const) {
      const config = JSON.parse(agents.codex.sessionEnv?.(own, options).CODEX_CONFIG ?? '{}')
      assert.strictEqual(config.web_search, search)
      assert.strictEqual(config['sandbox_workspace_write.network_access'], !('offline' in options && options.offline))
      assert.strictEqual(config['mcp_servers.test.enabled'], false)
      // Every command Codex doesn't read as safe asks Althar, so the irreversible list holds inside its sandbox (ADR-097).
      assert.strictEqual(agents.codex.sessionEnv?.(own, options).ALTHAR_APPROVAL_POLICY, 'untrusted')
    }
    assert.isTrue(JSON.parse(agents.codex.sessionEnv?.({}, {}).CODEX_CONFIG ?? '{}')['sandbox_workspace_write.network_access'])
  })
  it('allows OpenCode search and fetch globally and for both agents, but offline and off still ask', () => {
    const own = agents.opencode.launch('/usr/bin/node').env ?? {}
    for (const options of [{ web: true }, { web: false }, { web: true, offline: true }]) {
      const env = { ...own, ...agents.opencode.sessionEnv?.(own, options) }
      const config = JSON.parse(env.OPENCODE_CONFIG_CONTENT ?? '{}')
      for (const permission of [config.permission, config.agent.build.permission, config.agent.plan.permission]) {
        assert.strictEqual(permission.webfetch, options.web && !options.offline ? 'allow' : 'ask')
        assert.strictEqual(permission.websearch, options.web && !options.offline ? 'allow' : 'ask')
        assert.strictEqual(permission.bash, 'ask')
        assert.strictEqual(permission.edit, 'ask')
      }
    }
  })
})

it('keeps Copilot’s built-in tools available while self-approval stays off', () => {
  assert.notInclude(agents.copilot.launch('node').args, '--disable-builtin-mcps')
  assert.strictEqual(agents.copilot.options.held?.allow_all, 'off')
})
