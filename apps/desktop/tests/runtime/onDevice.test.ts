import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'

import { describe, expect, it, vi } from 'vitest'

import { agents, usingLocated } from '@althar/provider-adapters'
import { removeTreeSync } from '@althar/testing'
import { Effect } from 'effect'

import {
  deviceHere,
  envFound,
  HOST_COMMANDS,
  portalPath,
  relayOut,
  whereFound,
  whereScript,
  worktreeEnvironment,
} from '../../src/runtime/onDevice'

/*
 * The device outside a Flatpak (onDevice.ts): the person's own commands are
 * found and run out there, the document portal's paths are told apart, and
 * only what an agent was meant to have crosses.
 */

describe('the device outside a Flatpak', () => {
  it('is nowhere but a Flatpak: nothing is asked of it, and everything stays local', async () => {
    expect(await Effect.runPromise(deviceHere({}))).toBeUndefined()
  })

  it('tells the document portal’s path apart: one form in the sandbox, another on the device', () => {
    expect(portalPath('/run/flatpak/doc/abc123/project', 1000)).toBe('/run/user/1000/doc/abc123/project')
    expect(portalPath('/run/flatpak/doc', 1000)).toBe('/run/user/1000/doc')
    expect(portalPath('/run/flatpak/docx/project', 1000)).toBe('/run/flatpak/docx/project')
    expect(portalPath('/run/user/1000/doc/abc123', 1000)).toBe('/run/user/1000/doc/abc123')
    expect(portalPath('/home/me/.var/app/dev.althar.app/data/althar/worktrees/p/t', 1000)).toBe(
      '/home/me/.var/app/dev.althar.app/data/althar/worktrees/p/t',
    )
  })

  it('translates the .git file and worktree paths for host git', () => {
    expect(worktreeEnvironment('/run/flatpak/doc/abc123/repo', 'gitdir: /run/flatpak/doc/abc123/repo/.git/worktrees/task\n', 1000)).toEqual(
      {
        GIT_DIR: '/run/user/1000/doc/abc123/repo/.git/worktrees/task',
        GIT_WORK_TREE: '/run/user/1000/doc/abc123/repo',
      },
    )
    expect(HOST_COMMANDS).toEqual(['opencode', 'claude', 'codex', 'copilot', 'junie', 'grok', 'kimi', 'vibe-acp', 'qwen'])
  })

  it('carries out to the device, for every agent it may run there, its account’s home and what its launch sets', () => {
    const facts = { env: { HOME: '/home/me', PATH: '/usr/bin' }, uid: 1000, ambient: {} } satisfies Parameters<typeof relayOut>[2]
    const missing = Object.values(agents)
      .filter((agent) => agent.cli !== undefined && (HOST_COMMANDS as ReadonlyArray<string>).includes(agent.cli.name))
      .flatMap((agent) => {
        const spec = agent.launch('/usr/bin/node')
        const names = [...new Set([agent.home.variable, ...Object.keys(spec.env ?? {}), ...(spec.inheritEnv ?? [])])]
        // An account's home, and whatever the agent inherits, as an executor would set them; its launch's own as they are.
        const env = { ...Object.fromEntries(names.map((name) => [name, '/home/me/.althar/accounts/work'])), ...spec.env }
        const crossed = relayOut({ command: agent.cli?.name ?? '', args: [] }, { env }, facts).args
        return names.filter((name) => !crossed.some((arg) => arg.startsWith(`--env=${name}=`))).map((name) => `${agent.id}: ${name}`)
      })
    expect(missing).toEqual([])
  })

  it('carries the replay server’s base URLs out to the device when set, even as the sandbox has them, and not when unset', () => {
    const facts = {
      env: { HOME: '/home/me', PATH: '/usr/bin' },
      uid: 1000,
      ambient: { ANTHROPIC_BASE_URL: 'http://127.0.0.1:8787', OPENAI_BASE_URL: 'http://127.0.0.1:8787/v1' },
    } satisfies Parameters<typeof relayOut>[2]
    const spec = { command: 'codex', args: [] }
    const set = relayOut(spec, { env: { ...facts.ambient, OPENAI_API_KEY: 'test-key' } }, facts).args
    expect(set).toContain('--env=ANTHROPIC_BASE_URL=http://127.0.0.1:8787')
    expect(set).toContain('--env=OPENAI_BASE_URL=http://127.0.0.1:8787/v1')
    expect(set.some((arg) => arg.includes('API_KEY'))).toBe(false)
    expect(relayOut(spec, { env: {} }, { ...facts, ambient: {} }).args.some((arg) => arg.includes('BASE_URL'))).toBe(false)
  })

  it('takes a launch out to the device with the names it needs and what the agent was given, and nothing else', () => {
    const facts = {
      env: { HOME: '/home/me', PATH: '/usr/bin:/bin', XDG_RUNTIME_DIR: '/run/user/1000' },
      uid: 1000,
      ambient: { PATH: '/app/bin:/usr/bin', XDG_DATA_HOME: '/home/me/.var/app/dev.althar.app/data' },
    } satisfies Parameters<typeof relayOut>[2]
    const spec = {
      command: '/run/flatpak/doc/abc123/repo/opencode',
      args: ['acp', '/run/flatpak/doc/abc123/repo'],
      env: {},
      inheritEnv: [],
    }
    const at = {
      cwd: '/run/flatpak/doc/abc123/repo',
      env: {
        PATH: '/app/bin:/usr/bin',
        XDG_DATA_HOME: '/home/me/.var/app/dev.althar.app/data/althar/accounts/a',
        GIT_TERMINAL_PROMPT: '0',
      },
    }
    const launched = relayOut(spec, at, facts)
    expect(launched.command).toBe('flatpak-spawn')
    expect(launched.inheritEnv).toEqual(['DBUS_SESSION_BUS_ADDRESS'])
    for (const flag of ['--watch-bus', '--host', '--clear-env']) expect(launched.args).toContain(flag)
    expect(launched.args).toContain('--env=HOME=/home/me')
    // The device's own PATH, never the sandbox's.
    expect(launched.args).toContain('--env=PATH=/usr/bin:/bin')
    expect(launched.args).not.toContain('--env=PATH=/app/bin:/usr/bin')
    // What an executor set for the agent crosses; what is only the sandbox's own does not.
    expect(launched.args).toContain('--env=XDG_DATA_HOME=/home/me/.var/app/dev.althar.app/data/althar/accounts/a')
    expect(launched.args).toContain('--env=GIT_TERMINAL_PROMPT=0')
    // Nothing reaches the device's ssh agent: the device's session is cleared first.
    expect(launched.args.some((arg) => arg.startsWith('--env=SSH_AUTH_SOCK'))).toBe(false)
    expect(launched.args).toContain('--directory=/run/user/1000/doc/abc123/repo')
    expect(launched.args.slice(-3)).toEqual(['/run/user/1000/doc/abc123/repo/opencode', 'acp', '/run/user/1000/doc/abc123/repo'])
  })

  // Through this computer's own PATH, which only a Linux's is like the Flatpak's.
  it.skipIf(process.platform === 'win32')(
    'runs an npm-installed agent out there with its own folder first on the PATH, where its Node is',
    () => {
      // Copilot as nvm installs it: off the device session's PATH, beside the Node its `#!/usr/bin/env node` needs.
      const found = '/home/me/.nvm/versions/node/v22.20.0/bin/copilot'
      const facts = { env: { HOME: '/home/me', PATH: '/usr/bin:/bin' }, uid: 1000, ambient: process.env } satisfies Parameters<
        typeof relayOut
      >[2]
      const copilot = usingLocated(agents.copilot, () => ({
        command: found,
        whose: 'theirs',
        out: (spec) => (at) => relayOut(spec, at, facts),
      }))
      const spec = copilot.launch('/usr/bin/node')
      const launched = spec.onDevice?.({ env: { ...process.env, ...spec.env } })
      // Its folder, then the device's own PATH: nothing of the sandbox's.
      expect(launched?.args.filter((arg) => arg.startsWith('--env=PATH='))).toEqual([
        '--env=PATH=/home/me/.nvm/versions/node/v22.20.0/bin:/usr/bin:/bin',
      ])
    },
  )

  it.skipIf(process.platform === 'win32')('finds the person’s editors out there, beside their agents', async () => {
    // What the sandbox reaches the device by, here this computer itself, with an editor and an agent in the person's own folder.
    const at = mkdtempSync(join(tmpdir(), 'althar-device-'))
    const puts = (name: string, script: string) => writeFileSync(join(at, name), `#!/bin/sh\n${script}\n`, { mode: 0o755 })
    puts('flatpak-spawn', 'shift\nexec "$@"')
    puts('zed', 'exit 0')
    puts('codex', 'exit 0')
    vi.stubEnv('PATH', `${at}${delimiter}${process.env.PATH}`)
    try {
      const device = await Effect.runPromise(deviceHere({ ...process.env, FLATPAK_ID: 'dev.althar.app' }))
      expect(device?.onDevice.reachable).toBe(true)
      expect(device?.onDevice.where('codex')).toBe(join(at, 'codex'))
      expect(device?.onDevice.where('zed')).toBe(join(at, 'zed'))
    } finally {
      vi.unstubAllEnvs()
      removeTreeSync(at)
    }
  })

  it('finds the person’s commands where the device’s shell and installers put them', () => {
    const script = whereScript(HOST_COMMANDS)
    expect(script).toContain('command -v "$name"')
    expect(script).toContain('$HOME/.local/bin')
    expect(script).toContain('opencode claude codex')
    expect([...whereFound('opencode\t/home/me/.local/bin/opencode\ncodex\t/usr/bin/codex\n')]).toEqual([
      ['opencode', '/home/me/.local/bin/opencode'],
      ['codex', '/usr/bin/codex'],
    ])
    expect([...whereFound('nothing\n')]).toEqual([])
    expect(envFound('HOME=/home/me\nA=b=c\n\n')).toEqual({ HOME: '/home/me', A: 'b=c' })
  })
})
