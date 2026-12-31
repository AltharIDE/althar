import { existsSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { type Located, locate, namesOf, programName, quoted, usingLocated, usualDirs } from '../../src/programs/installs'
import { agents, bundledClaude, bundledCodex, isMusl, type LaunchSpec, type OutOnDevice } from '../../src/registry/registry'

/* Finding an agent's command, on a Mac, Windows or Linux: the person's own first, then Althar's copies. */

const is =
  (...paths: Array<string>) =>
  (path: string) =>
    paths.includes(path)
const none = { bundled: null, kept: null }

describe('finding an agent’s command', () => {
  it('is the bare name on the PATH, else the full path where an installer put it, else the copy that ships, else the one downloaded', () => {
    const on = (env: Record<string, string>, dirs: Array<string>, ...paths: Array<string>) => ({
      env,
      dirs,
      platform: 'darwin',
      isExecutable: is(...paths),
    })
    expect(
      locate('opencode', { bundled: null, kept: '/kept/opencode' }, on({ PATH: '/a:/b' }, ['/usual'], '/b/opencode', '/usual/opencode')),
    ).toEqual({
      command: 'opencode',
      whose: 'theirs',
    })
    expect(
      locate('opencode', { bundled: null, kept: '/kept/opencode' }, on({ PATH: '/a' }, ['/usual'], '/usual/opencode', '/kept/opencode')),
    ).toEqual({
      command: '/usual/opencode',
      whose: 'theirs',
    })
    expect(locate('claude', { bundled: '/app/claude', kept: '/kept/claude' }, on({ PATH: '' }, [], '/app/claude', '/kept/claude'))).toEqual(
      {
        command: '/app/claude',
        whose: 'bundled',
      },
    )
    expect(locate('opencode', { bundled: null, kept: '/kept/opencode' }, on({ PATH: '' }, [], '/kept/opencode'))).toEqual({
      command: '/kept/opencode',
      whose: 'althar',
    })
    expect(locate('opencode', none, on({ PATH: '' }, []))).toBeNull()
  })

  it('on Windows, finds a command by PATHEXT’s endings on its Path, always by its full path', () => {
    const env = { Path: 'C:\\Tools;C:\\Users\\me\\AppData\\Roaming\\npm', PATHEXT: '.COM;.EXE;.BAT;.CMD' }
    expect(namesOf('code', 'win32', env, true)).toEqual(['code.com', 'code.exe', 'code.bat', 'code.cmd'])
    expect(
      locate('opencode', none, {
        env,
        dirs: [],
        platform: 'win32',
        isExecutable: is('C:\\Users\\me\\AppData\\Roaming\\npm\\opencode.exe'),
      }),
    ).toEqual({ command: 'C:\\Users\\me\\AppData\\Roaming\\npm\\opencode.exe', whose: 'theirs' })
    // An npm shim only runs through a shell: an agent, started without one, never takes it; an editor's command may.
    expect(namesOf('claude', 'win32', env)).toEqual(['claude.com', 'claude.exe'])
    expect(namesOf('code', 'win32', env, true)).toContain('code.cmd')
    expect(
      locate(
        'claude',
        { bundled: 'C:\\Althar\\claude.exe', kept: null },
        {
          env,
          dirs: [],
          platform: 'win32',
          isExecutable: is('C:\\Users\\me\\AppData\\Roaming\\npm\\claude.cmd', 'C:\\Althar\\claude.exe'),
        },
      ),
    ).toEqual({ command: 'C:\\Althar\\claude.exe', whose: 'bundled' })
    expect(programName('opencode', 'win32')).toBe('opencode.exe')
    expect(programName('opencode', 'linux')).toBe('opencode')
    expect(usualDirs('win32', 'C:\\Users\\me', { APPDATA: 'C:\\Users\\me\\AppData\\Roaming' })).toContain(
      'C:\\Users\\me\\AppData\\Roaming\\npm',
    )
    expect(usualDirs('linux', '/home/me', {})).toContain('/home/me/.local/bin')
    expect(usualDirs('darwin', '/Users/me', {})).toContain('/opt/homebrew/bin')
  })

  it('quotes a path for a shell only where it has to, as each system’s shell reads it', () => {
    expect(quoted('/a/b-c/d.e', 'darwin')).toBe('/a/b-c/d.e')
    expect(quoted('/a b', 'darwin')).toBe("'/a b'")
    expect(quoted("/o'neil/x", 'linux')).toBe(`'/o'\\''neil/x'`)
    expect(quoted('C:\\Program Files\\x.exe', 'win32')).toBe('"C:\\Program Files\\x.exe"')
    expect(quoted('C:\\Tools\\x.exe', 'win32')).toBe('C:\\Tools\\x.exe')
    // Outside Windows a backslash is a shell's escape, so a path with one is quoted.
    expect(quoted('/Users/me/a\\b/opencode', 'darwin')).toBe("'/Users/me/a\\b/opencode'")
  })

  it('starts an npm-installed Node script found off the PATH with its own folder first there, where its Node is', () => {
    const where = process.platform === 'win32' ? 'C:\\npm\\copilot.exe' : '/opt/homebrew/bin/copilot'
    const copilot = usingLocated(agents.copilot, () => ({ command: where, whose: 'theirs' }))
    const path = copilot.launch('node').env?.PATH ?? ''
    expect(path.startsWith(where.slice(0, where.lastIndexOf(process.platform === 'win32' ? '\\' : '/')))).toBe(true)
    // Its version says the same; on the PATH already, or a copy Althar keeps, it has the PATH it has.
    expect(copilot.version?.('node').env?.PATH).toBe(path)
    expect(usingLocated(agents.copilot, () => ({ command: 'copilot', whose: 'theirs' })).launch('node').env?.PATH).toBeUndefined()
    expect(usingLocated(agents.copilot, () => ({ command: '/kept/copilot', whose: 'althar' })).launch('node').env?.PATH).toBeUndefined()
    // An agent whose command is a program of its own keeps the PATH it has.
    expect(
      usingLocated(agents.grok, () => ({ command: '/Users/me/.grok/bin/grok', whose: 'theirs' })).launch('node').env?.PATH,
    ).toBeUndefined()
  })

  it('points every command the agent runs at it, looked up each time, and names it in what the person runs to sign in', () => {
    let found: { command: string; whose: 'theirs' | 'bundled' | 'althar' } | null = null
    const pointed = usingLocated(agents.opencode, () => found)
    expect(pointed.launch('node').command).toBe('opencode')
    expect(pointed.signIn.login).toBe('opencode auth login --standalone')
    found = { command: '/kept/opencode', whose: 'althar' }
    expect(pointed.launch('node')).toMatchObject({ command: '/kept/opencode', args: ['acp'] })
    expect(pointed.signIn.status?.('node').command).toBe('/kept/opencode')
    expect(pointed.signIn.statusFallback?.('node')).toMatchObject({ command: '/kept/opencode', args: ['auth', 'list'] })
    expect(pointed.version?.('node').command).toBe('/kept/opencode')
    expect(pointed.usageLimits?.('node')).toMatchObject({
      command: '/kept/opencode',
      args: ['api', '--standalone', 'experimental.usage.limits'],
    })
    expect(pointed.signIn.login).toBe('/kept/opencode auth login --standalone')
    found = { command: 'opencode', whose: 'theirs' }
    expect(pointed.signIn.login).toBe('opencode auth login --standalone')
    const codex = usingLocated(agents.codex, () => found)
    expect(codex.launch('node').command).toBe('node')
    found = { command: '/device/codex', whose: 'theirs' }
    expect(codex.signIn.status?.('node')).toMatchObject({
      command: '/device/codex',
      args: ['-c', 'analytics.enabled=false', 'login', 'status'],
    })
    const codexLogin = codex.signIn.inApp
    expect(codexLogin?.kind).toBe('codex-app-server')
    if (codexLogin?.kind === 'codex-app-server')
      expect(codexLogin.run('node')).toMatchObject({ command: '/device/codex', args: ['-c', 'analytics.enabled=false', 'app-server'] })
    expect(codex.signIn.logout?.run('node')).toMatchObject({ command: '/device/codex', args: ['-c', 'analytics.enabled=false', 'logout'] })
    expect(codex.version?.('node')).toMatchObject({ command: '/device/codex', args: ['-c', 'analytics.enabled=false', '--version'] })
    expect(codex.usage?.run('node')).toMatchObject({ command: '/device/codex', args: ['-c', 'analytics.enabled=false', 'app-server'] })
    expect(codex.signIn.login).toBe('/device/codex login')
  })

  it('has Codex’s adapter drive the person’s own Codex where they have one, else the one Althar downloaded, else its own', () => {
    let found: Located | null = { command: '/home/me/.local/bin/codex', whose: 'theirs' }
    const codex = usingLocated(agents.codex, () => found)
    expect(codex.launch('node')).toMatchObject({ command: 'node', env: { CODEX_PATH: '/home/me/.local/bin/codex' } })
    found = { command: 'codex', whose: 'theirs' }
    expect(codex.launch('node').env?.CODEX_PATH).toBe('codex')
    // Not theirs: the adapter's own Codex, as before.
    found = { command: '/bundled/codex', whose: 'bundled' }
    expect(codex.launch('node').env?.CODEX_PATH).toBeUndefined()
    found = { command: '/kept/codex', whose: 'althar' }
    expect(codex.launch('node').env?.CODEX_PATH).toBe('/kept/codex')
    found = null
    expect(codex.launch('node').env?.CODEX_PATH).toBeUndefined()
    // Out on the device (a Flatpak's host), it is reached its own way.
    found = { command: '/device/codex', whose: 'theirs', out: (spec) => () => spec }
    expect(codex.launch('node').env?.CODEX_PATH).toBeUndefined()
    // Unless what the adapter drives is a bridge that runs it out there, as a Flatpak's Codex is: told the copy found.
    const bridged = usingLocated(
      { ...agents.codex, cli: { name: 'codex', drivenBy: 'ALTHAR_CODEX_PROGRAM', drivesOutThere: true } },
      () => found,
    )
    expect(bridged.launch('node').env?.ALTHAR_CODEX_PROGRAM).toBe('/device/codex')
    found = null
    expect(bridged.launch('node').env?.ALTHAR_CODEX_PROGRAM).toBeUndefined()
    // An agent without such a variable is launched as it was.
    expect(usingLocated(agents.grok, () => ({ command: '/x/grok', whose: 'theirs' })).launch('node').env?.CODEX_PATH).toBeUndefined()
  })

  it('carries a copy that lives out on the device with the spec that names it, so an executor runs it there', () => {
    const seen: Array<{ command: string; args: ReadonlyArray<string> }> = []
    const out: (spec: LaunchSpec) => OutOnDevice = (spec) => (at) => {
      seen.push({ command: spec.command, args: spec.args })
      return { command: 'flatpak-spawn', args: ['--host', spec.command, ...spec.args], env: { A: at.env.A ?? 'b' } }
    }
    const pointed = usingLocated(agents.opencode, () => ({ command: '/device/opencode', whose: 'theirs', out }))
    const spec = pointed.launch('node')
    expect(spec.command).toBe('/device/opencode')
    expect(spec.onDevice?.({ cwd: '/w', env: {} })).toEqual({
      command: 'flatpak-spawn',
      args: ['--host', '/device/opencode', 'acp'],
      env: { A: 'b' },
    })
    expect(seen).toEqual([{ command: '/device/opencode', args: ['acp'] }])
    // OpenCode 1.x's fallback status read runs there too, not in the sandbox.
    expect(pointed.signIn.statusFallback?.('node').onDevice?.({ cwd: '/w', env: {} })).toMatchObject({
      command: 'flatpak-spawn',
      args: ['--host', '/device/opencode', 'auth', 'list'],
    })
    // What the person runs to sign in names the same copy, where their shell finds it.
    expect(pointed.signIn.login).toBe('/device/opencode auth login --standalone')
    // Codex's usage read runs on the device with the copy that is there, like its sign-in.
    const codexOut = usingLocated(agents.codex, () => ({ command: '/device/codex', whose: 'theirs', out })).usage?.run('node')
    expect(codexOut?.command).toBe('/device/codex')
    expect(codexOut?.onDevice?.({ cwd: '/w', env: {} })).toMatchObject({
      command: 'flatpak-spawn',
      args: ['--host', '/device/codex', '-c', 'analytics.enabled=false', 'app-server'],
    })
    // A copy here is as it was: no carrying anywhere.
    expect(usingLocated(agents.opencode, () => ({ command: '/kept/opencode', whose: 'althar' })).launch('node').onDevice).toBeUndefined()
  })

  it('points Claude Code’s sign-in, status and version, never its adapter, at the copy that ships', () => {
    const pointed = usingLocated(agents['claude-code'], () => ({ command: '/app/claude', whose: 'bundled' }))
    expect(pointed.launch('node').command).toBe('node')
    expect(pointed.signIn.status?.('node').command).toBe('/app/claude')
    const claudeLogin = pointed.signIn.inApp
    expect(claudeLogin?.kind).toBe('claude-login')
    if (claudeLogin?.kind === 'claude-login') expect(claudeLogin.run('node').command).toBe('/app/claude')
    expect(pointed.signIn.logout?.run('node').command).toBe('/app/claude')
    expect(pointed.version?.('node').command).toBe('/app/claude')
    expect(pointed.signIn.login).toBe('/app/claude auth login')
  })

  it('names a copy inside the app’s sandbox through the app, so the person’s own terminal can run the sign-in', () => {
    // The bundled copy lives under /app, which exists only inside a Flatpak: a host terminal reaches it through the app.
    const bundled = usingLocated(agents['claude-code'], () => ({ command: '/app/claude', whose: 'bundled' }), 'dev.althar.app')
    expect(bundled.signIn.login).toBe('flatpak run --command=/app/claude dev.althar.app auth login')
    // The person's own copy, and one Althar downloaded under the profile, are paths their terminal already reaches.
    const theirs = usingLocated(agents['claude-code'], () => ({ command: '/usr/bin/claude', whose: 'theirs' }), 'dev.althar.app')
    expect(theirs.signIn.login).toBe('/usr/bin/claude auth login')
    const downloaded = usingLocated(
      agents['claude-code'],
      () => ({ command: '/home/me/.var/app/dev.althar.app/data/althar/agents/claude-code/current/claude', whose: 'althar' }),
      'dev.althar.app',
    )
    expect(downloaded.signIn.login).toBe('/home/me/.var/app/dev.althar.app/data/althar/agents/claude-code/current/claude auth login')
  })

  it('finds the Claude Code the Agent SDK ships for this computer, and none for one it has no build for', () => {
    expect(bundledClaude()).toMatch(/claude-agent-sdk-[a-z0-9-]+[/\\]claude(\.exe)?$/)
    expect(bundledClaude('plan9', 'mips')).toBeNull()
    expect(isMusl('darwin')).toBe(false)
  })

  it('finds the Codex its adapter ships as its own program, which needs no Node on the PATH', () => {
    const codex = bundledCodex()
    expect(codex).toMatch(/[/\\]vendor[/\\][a-z0-9_-]+[/\\]bin[/\\]codex(\.exe)?$/)
    expect(existsSync(codex ?? '')).toBe(true)
    expect(bundledCodex('plan9', 'mips')).toBeNull()
  })
})
