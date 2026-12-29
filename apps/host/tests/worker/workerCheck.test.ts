import { existsSync, lstatSync, mkdirSync, readFileSync, readlinkSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { agents, BWRAP_TRY, type AgentDefinition } from '@althar/provider-adapters'
import { fakeAgentMain } from '@althar/provider-adapters/testing'
import { describe, expect, it } from 'vitest'

import {
  apparmorRule,
  checkHere,
  checkPrograms,
  checkSandbox,
  checkTools,
  checkWorker,
  holding,
  linkShipped,
  offeredModels,
  readinessLines,
  sandboxFix,
  shippedSandbox,
  workerPath,
  type CheckSystem,
} from '../../src/worker/workerCheck'
import { temporary } from '../support'

/*
 * A worker's check of itself (apps/host/src/worker/workerCheck.ts), on a machine stood in for: whether its agents' sandbox
 * starts, why not and what lets it, its tools, and each signed-in agent started once.
 */

const PATH = '/w/bin:/home/althar/.local/bin:/usr/local/bin:/usr/bin:/bin:/r/node/bin'

const machine = (given: Partial<CheckSystem> & { readonly has?: ReadonlyArray<string> } = {}): CheckSystem & { readonly ran: string[] } => {
  const ran: string[] = []
  const has = given.has ?? ['/w/bin/bwrap', '/w/bin/socat', '/usr/bin/systemd-run']
  return {
    ran,
    run: async (command, args) => {
      ran.push([command, ...args].join(' '))
      return { ok: true, stdout: '', stderr: '' }
    },
    read: () => undefined,
    executable: (path) => has.includes(path),
    startAgent: async () => [],
    now: () => 1_000,
    ...given,
  }
}

describe('its agents’ sandbox', () => {
  it('starts bubblewrap as a run would: the first on its PATH, in a user unit with no new privileges', async () => {
    const here = machine()
    expect(await checkSandbox(PATH, '/p', here)).toEqual({ starts: true, bwrap: '/w/bin/bwrap' })
    expect(here.ran).toEqual([
      `/usr/bin/systemd-run --user --quiet --wait --pipe --collect --property=NoNewPrivileges=yes -- /w/bin/bwrap ${BWRAP_TRY.join(' ')}`,
    ])
  })

  it('says what it lacks before trying', async () => {
    expect(await checkSandbox(PATH, '/p', machine({ has: ['/w/bin/socat'] }))).toEqual({ starts: false, problem: 'NoBubblewrap' })
    expect(await checkSandbox(PATH, '/p', machine({ has: ['/w/bin/bwrap'] }))).toEqual({ starts: false, problem: 'NoSocat' })
  })

  it('says why bubblewrap can’t make a namespace, from the kernel’s own switches, and what lets it', async () => {
    const refused = (switches: Readonly<Record<string, string>>) =>
      machine({
        run: async () => ({ ok: false, stdout: '', stderr: 'bwrap: setting up uid map: Permission denied' }),
        read: (path) => switches[path],
      })
    const apparmor = await checkSandbox(
      PATH,
      '/home/althar/.local/share/althar-worker-program',
      refused({ '/proc/sys/kernel/apparmor_restrict_unprivileged_userns': '1\n' }),
    )
    expect(apparmor).toEqual({
      starts: false,
      problem: 'NoUserNamespaces',
      fix: sandboxFix('apparmor', '/home/althar/.local/share/althar-worker-program'),
    })
    expect(await checkSandbox(PATH, '/p', refused({ '/proc/sys/kernel/unprivileged_userns_clone': '0' }))).toMatchObject({
      problem: 'NoUserNamespaces',
      fix: expect.stringContaining('kernel.unprivileged_userns_clone=1'),
    })
    expect(await checkSandbox(PATH, '/p', refused({ '/proc/sys/user/max_user_namespaces': '0' }))).toMatchObject({
      fix: expect.stringContaining('user.max_user_namespaces=15000'),
    })
    expect(await checkSandbox(PATH, '/p', refused({}))).toEqual({ starts: false, problem: 'Failed' })
    // No rule for a folder it can't say safely: the problem alone.
    expect(await checkSandbox(PATH, "/home/o'brien/x", refused({ '/proc/sys/kernel/apparmor_restrict_unprivileged_userns': '1' }))).toEqual(
      { starts: false, problem: 'NoUserNamespaces' },
    )
  })

  it('gives AppArmor’s rule for this worker’s own bubblewrap alone, one line to copy, and none for a path it can’t say safely', () => {
    const fix = sandboxFix('apparmor', '/home/althar/.local/share/althar-worker-program')
    expect(fix).toBe(
      `sudo sh -c 'printf "%s\\n" "abi <abi/4.0>," "include <tunables/global>" "profile althar-worker-bwrap /home/althar/.local/share/althar-worker-program/bundle-*/**/bwrap flags=(unconfined) {" "  userns," "  include if exists <local/althar-worker-bwrap>" "}" > /etc/apparmor.d/althar-worker-bwrap && apparmor_parser -r /etc/apparmor.d/althar-worker-bwrap'`,
    )
    expect(fix).not.toContain('\n')
    expect(sandboxFix('apparmor', "/home/o'brien/x")).toBeUndefined()
    expect(sandboxFix('apparmor', '/home/a b/x')).toBeUndefined()
  })

  it('writes the same rule a root login’s setup writes', () => {
    const script = readFileSync(join(import.meta.dirname, '../../bootstrap/ssh.sh'), 'utf8')
    const quoted = apparmorRule('$1')
      .split('\n')
      .map((line) => (line.includes('$1') ? `"${line}"` : `'${line}'`))
      .join(' ')
    expect(script).toContain(`printf '%s\\n' ${quoted} > /etc/apparmor.d/althar-worker-bwrap.new`)
  })
})

describe('what it ships and finds', () => {
  it('finds bubblewrap and ripgrep in Codex’s own package, and socat in its tools', () => {
    expect(shippedSandbox('/r', '/r/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin/codex')).toEqual({
      bwrap: '/r/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap',
      rg: '/r/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-path/rg',
      socat: '/r/tools/bin/socat',
    })
    expect(shippedSandbox('/r', null)).toEqual({ socat: '/r/tools/bin/socat' })
  })

  it('finds them in its own tools first, where a worker’s release keeps them whichever agents it has', () => {
    const release = temporary()
    mkdirSync(join(release, 'tools', 'bin'), { recursive: true })
    for (const name of ['bwrap', 'rg', 'socat']) writeFileSync(join(release, 'tools', 'bin', name), name, { mode: 0o700 })
    const tools = join(release, 'tools', 'bin')
    // Codex not downloaded, or there: its own copies are the release's.
    for (const codex of [null, join(release, 'node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin/codex')])
      expect(shippedSandbox(release, codex)).toEqual({ bwrap: join(tools, 'bwrap'), rg: join(tools, 'rg'), socat: join(tools, 'socat') })
  })

  it('links each into its bin through current, and drops a link to what the release no longer carries', async () => {
    const folder = temporary()
    const release = join(folder, 'release')
    mkdirSync(release)
    writeFileSync(join(release, 'bwrap'), '')
    await linkShipped(folder, { bwrap: join(release, 'bwrap'), socat: join(release, 'socat') }, existsSync)
    expect(readlinkSync(join(folder, 'bin', 'bwrap'))).toBe(join(release, 'bwrap'))
    expect(existsSync(join(folder, 'bin', 'socat'))).toBe(false)
    await linkShipped(folder, { bwrap: undefined }, existsSync)
    expect(() => lstatSync(join(folder, 'bin', 'bwrap'))).toThrow()
  })

  it('runs, reads and looks at this computer’s own programs and files', async () => {
    const folder = temporary()
    const script = join(folder, 'script')
    writeFileSync(script, '#!/bin/sh\nprintf out; printf err >&2\n[ "$1" = ok ]\n', { mode: 0o700 })
    writeFileSync(join(folder, 'plain'), 'words', { mode: 0o600 })
    expect(await checkHere.run(script, ['ok'])).toEqual({ ok: true, stdout: 'out', stderr: 'err' })
    expect(await checkHere.run(script, ['no'], { timeout: 5000, env: { PATH: '/usr/bin:/bin' } })).toMatchObject({ ok: false })
    expect(checkHere.read(join(folder, 'plain'))).toBe('words')
    expect(checkHere.read(join(folder, 'missing'))).toBeUndefined()
    expect(checkHere.executable(script)).toBe(true)
    expect(checkHere.executable(join(folder, 'plain'))).toBe(false)
  })

  it('puts its sandbox’s programs first and its own Node last, as the worker does', () => {
    expect(workerPath('/w', '/r', { HOME: '/home/althar' })).toBe(
      '/w/bin:/home/althar/.local/bin:/home/althar/.bun/bin:/home/althar/.cargo/bin:/usr/local/bin:/usr/bin:/bin:/r/node/bin',
    )
  })

  it('says each tool on the PATH with its version', async () => {
    const here = machine({
      has: ['/usr/bin/git', '/home/althar/.local/bin/uv', '/usr/bin/go'],
      run: async (command) => ({
        ok: true,
        stdout: command.endsWith('git') ? 'git version 2.43.0\n' : command.endsWith('uv') ? 'uv 0.13.10 (abc 2026-11-01)' : '',
        stderr: '',
      }),
    })
    expect(await checkTools(PATH, here)).toEqual([
      { name: 'git', version: '2.43.0' },
      { name: 'uv', version: '0.13.10' },
      { name: 'go', version: 'unknown' },
    ])
  })
})

describe('its agents, started once', () => {
  it('reads the models a session offers from its own option', () => {
    const options = [
      { id: 'mode', name: 'Mode', category: 'mode', values: ['ask'] },
      {
        id: 'model',
        name: 'Model',
        category: 'model',
        values: ['opus', 'sonnet'],
        choices: [
          { value: 'opus', name: 'Claude Opus 5.5' },
          { value: 'sonnet', name: 'Claude Sonnet 5.5' },
        ],
      },
    ]
    expect(offeredModels(agents['claude-code'], options as never)).toEqual([
      { id: 'opus', name: 'Claude Opus 5.5' },
      { id: 'sonnet', name: 'Claude Sonnet 5.5' },
    ])
    // An agent whose option is by another id is read by its category; one with no names, by its values.
    const elsewhere = [{ id: 'llm', name: 'Model', category: 'model', values: ['gpt-6.2'] }]
    expect(offeredModels({ ...agents.codex, options: { ...agents.codex.options, model: 'model' } }, elsewhere as never)).toEqual([
      { id: 'gpt-6.2', name: 'gpt-6.2' },
    ])
    expect(offeredModels(agents.codex, [options[0]] as never)).toEqual([])
  })

  it('starts each signed-in agent with the sandbox as found, keeps why one couldn’t, and writes what it found', async () => {
    const folder = temporary()
    const started: Array<{ id: string; program: string; sandbox: boolean }> = []
    const here = machine({
      startAgent: async (definition, program, _env, sandbox) => {
        started.push({ id: definition.id, program, sandbox })
        if (definition.id === 'codex') throw new Error('Not signed in.\nmore')
        return [{ id: 'opus', name: 'Claude Opus 5.5' }]
      },
    })
    const found = await checkWorker(
      {
        folder,
        current: '/r',
        program: '/p',
        agents: [
          { id: 'claude-code', name: 'Claude Code', definition: agents['claude-code'], signedIn: true },
          { id: 'codex', name: 'Codex', definition: agents.codex, signedIn: true },
          { id: 'opencode', name: 'OpenCode', definition: agents.opencode, signedIn: false },
        ],
      },
      { ...here, executable: (path) => /\/(bwrap|socat)$/u.test(path) && path.startsWith(join(folder, 'bin')) },
    )
    expect(started).toEqual([
      { id: 'claude-code', program: join(folder, 'agents', 'claude-code'), sandbox: true },
      { id: 'codex', program: join(folder, 'agents', 'codex'), sandbox: true },
    ])
    expect(found.agents).toEqual([
      { id: 'claude-code', name: 'Claude Code', signedIn: true, started: true, models: [{ id: 'opus', name: 'Claude Opus 5.5' }] },
      { id: 'codex', name: 'Codex', signedIn: true, started: false, message: 'Not signed in.', models: [] },
      { id: 'opencode', name: 'OpenCode', signedIn: false, models: [] },
    ])
    // An agent that couldn't start is said too: the workspace keeps work from it there, with why.
    expect(readFileSync(join(folder, 'readiness'), 'utf8')).toBe(
      'observed\t1000\nsandbox\tstarts\nmodel\tclaude-code\topus\tClaude Opus 5.5\nagent\tclaude-code\tstarts\nagent\tcodex\tfails\tNot signed in.\n',
    )
  })

  it('starts an agent on this computer as a run does, in a folder of its own it then removes, and says the models it offers', async () => {
    const folder = temporary()
    const program = join(folder, 'agent')
    writeFileSync(program, `#!/bin/sh\nprintf '%s' "$PWD" > '${join(folder, 'cwd')}'\nexec bun '${fakeAgentMain}'\n`, { mode: 0o700 })
    // An agent as the fake: its own mode and model options, by the ids a session asks for them by.
    const asFake = (definition: AgentDefinition) => ({
      ...definition,
      modes: { ...definition.modes, ask: 'ask' },
      options: { ...definition.options, mode: 'mode', model: 'model' },
    })
    const env = { PATH: process.env.PATH ?? '/usr/bin:/bin' }
    // Claude Code sends more as its session starts (its sandbox, as found); Codex nothing.
    expect(agents['claude-code'].sessionMeta).toBeDefined()
    expect(await checkHere.startAgent(asFake(agents['claude-code']), program, env, false)).toEqual([
      { id: 'small', name: 'Small' },
      { id: 'large', name: 'Large' },
    ])
    expect(agents.codex.sessionMeta).toBeUndefined()
    expect(await checkHere.startAgent(asFake(agents.codex), program, env, true)).toHaveLength(2)
    const cwd = readFileSync(join(folder, 'cwd'), 'utf8')
    expect(cwd).toContain('althar-worker-check-')
    expect(existsSync(cwd)).toBe(false)
    await expect(checkHere.startAgent(asFake(agents.codex), join(folder, 'missing'), env, false)).rejects.toBeDefined()
  })

  it('says why an agent couldn’t start in a line of its own words, and writes what it found only where it changed', async () => {
    const folder = temporary()
    const file = join(folder, 'readiness')
    const why: Readonly<Record<string, unknown>> = {
      'claude-code': 'Plain words.',
      codex: { not: 'an error' },
      opencode: new Error(`\n${'x'.repeat(400)}\nmore`),
    }
    let kept: string | undefined
    const here = {
      ...machine({
        startAgent: async (definition) => Promise.reject(why[definition.id]),
        read: (path) => (path === file ? kept : undefined),
      }),
      executable: (path: string) => /\/(bwrap|socat)$/u.test(path) && path.startsWith(join(folder, 'bin')),
    }
    const input = {
      folder,
      current: '/r',
      program: '/p',
      agents: (['claude-code', 'codex', 'opencode'] as const).map((id) => ({ id, name: id, definition: agents[id], signedIn: true })),
    }
    const found = await checkWorker(input, here)
    expect(found.agents.map((agent) => agent.message)).toEqual(['Plain words.', 'It couldn’t start.', `${'x'.repeat(299)}…`])
    kept = readFileSync(file, 'utf8')
    rmSync(file)
    await checkWorker(input, here)
    expect(existsSync(file)).toBe(false)
    expect(
      readinessLines({
        sandbox: { starts: true, bwrap: '/w/bin/bwrap' },
        tools: [],
        agents: [{ id: 'codex', name: 'Codex', signedIn: true, started: false, models: [] }],
      }),
    ).toBe('sandbox\tstarts\nagent\tcodex\tfails\tIt couldn’t start.\n')
  })

  it('writes its sandbox as soon as it is seen, while an agent still starts, and keeps what the last check found of the rest', async () => {
    const folder = temporary()
    const file = join(folder, 'readiness')
    writeFileSync(file, 'observed\t500\nsandbox\tfails\tNoUserNamespaces\nfix\tsudo sh -c x\ntool\tgit\t2.43.0\n')
    let started: () => void = () => undefined
    let seen: unknown
    const here = machine({
      has: [join(folder, 'bin', 'bwrap'), join(folder, 'bin', 'socat'), '/usr/bin/systemd-run'],
      read: (path) => (existsSync(path) ? readFileSync(path, 'utf8') : undefined),
      startAgent: () => new Promise((resolve) => (started = () => resolve([{ id: 'opus', name: 'Opus' }]))),
    })
    const checking = checkWorker(
      {
        folder,
        current: '/r',
        program: '/p',
        agents: [{ id: 'claude-code', name: 'Claude Code', definition: agents['claude-code'], signedIn: true }],
      },
      here,
      undefined,
      (sandbox) => (seen = sandbox),
    )
    // The administrator's fix shows while Claude Code hasn't started yet: the sandbox now, the tools of the check before.
    await expect.poll(() => seen).toEqual({ starts: true, bwrap: join(folder, 'bin', 'bwrap') })
    expect(readFileSync(file, 'utf8')).toBe('observed\t1000\nsandbox\tstarts\ntool\tgit\t2.43.0\n')
    started()
    await checking
    expect(readFileSync(file, 'utf8')).toBe('observed\t1000\nsandbox\tstarts\nmodel\tclaude-code\topus\tOpus\nagent\tclaude-code\tstarts\n')
  })

  it('never writes an older sight of its sandbox over a newer check’s, run beside it', async () => {
    const folder = temporary()
    const file = join(folder, 'readiness')
    // Check again saw the sandbox start at 2000, after the fix; the check that began at the service's start saw it fail at 1000
    // and ends only now.
    writeFileSync(file, 'observed\t2000\nsandbox\tstarts\n')
    const slow = machine({
      has: [join(folder, 'bin', 'bwrap'), join(folder, 'bin', 'socat'), '/usr/bin/systemd-run', join(folder, 'bin', 'git')],
      run: async (command) => ({ ok: command.endsWith('git'), stdout: 'git version 2.43.0', stderr: '' }),
      read: (path) =>
        path === '/proc/sys/kernel/apparmor_restrict_unprivileged_userns'
          ? '1\n'
          : existsSync(path)
            ? readFileSync(path, 'utf8')
            : undefined,
    })
    const found = await checkWorker({ folder, current: '/r', program: '/p', agents: [] }, slow)
    expect(found.sandbox).toMatchObject({ starts: false, problem: 'NoUserNamespaces' })
    // Its own sight stands for itself; the file keeps the newer one, with what this check found of the rest.
    expect(readFileSync(file, 'utf8')).toBe('observed\t2000\nsandbox\tstarts\ntool\tgit\t2.43.0\n')
    // A newer sight of its own writes over an older one.
    writeFileSync(file, 'observed\t500\nsandbox\tstarts\n')
    await checkWorker({ folder, current: '/r', program: '/p', agents: [] }, slow)
    expect(readFileSync(file, 'utf8')).toMatch(/^observed\t1000\nsandbox\tfails\tNoUserNamespaces\nfix\tsudo sh -c '/u)
  })

  it('never writes an older sight over a newer one published while it was between its read and its write', async () => {
    const folder = temporary()
    const file = join(folder, 'readiness')
    const has = [join(folder, 'bin', 'bwrap'), join(folder, 'bin', 'socat'), '/usr/bin/systemd-run']
    const read = (path: string) => (existsSync(path) ? readFileSync(path, 'utf8') : undefined)
    // The service's start: it saw the sandbox fail at 1000, read the file, and stops just before its write.
    let paused: () => void = () => undefined
    let reachedWrite = false
    const older = checkWorker(
      { folder, current: '/r', program: '/p', agents: [] },
      machine({
        has,
        run: async () => ({ ok: false, stdout: '', stderr: '' }),
        read: (path) => (path === '/proc/sys/kernel/apparmor_restrict_unprivileged_userns' ? '1\n' : read(path)),
      }),
      async (path, text) => {
        reachedWrite = true
        await new Promise<void>((resolve) => (paused = resolve))
        writeFileSync(path, text)
      },
    )
    await expect.poll(() => reachedWrite).toBe(true)
    // Check again, after the fix: it sees the sandbox start at 2000, and waits for the older write rather than going under it.
    let seen: unknown
    let probed = false
    const newer = checkWorker(
      { folder, current: '/r', program: '/p', agents: [] },
      machine({
        has,
        read,
        now: () => 2_000,
        run: async () => {
          probed = true
          return { ok: true, stdout: '', stderr: '' }
        },
      }),
      undefined,
      (sandbox) => (seen = sandbox),
    )
    // Its sandbox seen, it goes for the file: room for it to write under the older check, were there no lock.
    await expect.poll(() => probed).toBe(true)
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(seen).toBeUndefined()
    paused()
    await Promise.all([older, newer])
    expect(seen).toMatchObject({ starts: true })
    expect(readFileSync(file, 'utf8')).toBe('observed\t2000\nsandbox\tstarts\n')
    expect(existsSync(`${file}.lock`)).toBe(false)
  })

  it('takes a lock left by a check that died once it is stale', async () => {
    const folder = temporary()
    const lock = join(folder, 'readiness.lock')
    writeFileSync(lock, '')
    utimesSync(lock, new Date(Date.now() - 60_000), new Date(Date.now() - 60_000))
    expect(await holding(lock, async () => 'held')).toBe('held')
    expect(existsSync(lock)).toBe(false)
  })

  it('keeps tabs and new lines out of what it writes', () => {
    expect(
      readinessLines({
        sandbox: { starts: false, problem: 'NoUserNamespaces', fix: 'sudo sh -c\t"x"' },
        tools: [{ name: 'node', version: '24.11.0' }],
        agents: [{ id: 'codex', name: 'Codex', signedIn: true, started: true, models: [{ id: 'a\tb', name: 'A\nB' }] }],
      }),
    ).toBe('sandbox\tfails\tNoUserNamespaces\nfix\tsudo sh -c "x"\ntool\tnode\t24.11.0\nmodel\tcodex\ta b\tA B\nagent\tcodex\tstarts\n')
  })
})

describe('the programs its workspace’s MCP servers start', () => {
  it('finds each where it is, installs a package runner it lacks into its own folder, and says the rest missing', async () => {
    const folder = temporary()
    const file = join(folder, 'readiness')
    writeFileSync(file, 'observed\t500\nsandbox\tstarts\ntool\tgit\t2.43.0\nprogram\tdocker\tat\t/usr/bin/docker\nprogram\tgit\tmissing\n')
    const node = join(folder, 'tools', 'node', '24.11.0', 'bin')
    const installed: string[] = []
    const here = machine({
      has: ['/usr/bin/git', '/opt/tool', join(node, 'npx')],
      read: (path) => (existsSync(path) ? readFileSync(path, 'utf8') : undefined),
    })
    const found = await checkPrograms(
      { folder, current: '/r', programs: ['git', '/opt/tool', '/Users/me/.local/bin/git', 'npx', 'npx', 'tool2', 'uvx', '-rf'] },
      here,
      async (tool) => {
        installed.push(tool)
        if (tool === 'uv') throw new Error('No network.')
        return node
      },
    )
    const npx = join(folder, 'programs', 'npx')
    expect(found).toEqual([
      { name: 'git', path: '/usr/bin/git' },
      { name: '/opt/tool', path: '/opt/tool' },
      // A path of the person's computer that isn't here: the program by its name, on the worker's PATH.
      { name: '/Users/me/.local/bin/git', path: '/usr/bin/git' },
      { name: 'npx', path: npx },
      { name: 'tool2' },
      { name: 'uvx' },
    ])
    expect(installed).toEqual(['node', 'uv'])
    // npx runs on the Node it came with, whatever else the PATH has.
    expect(readFileSync(npx, 'utf8')).toBe(`#!/bin/sh\nPATH='${node}':"$PATH"\nexec '${join(node, 'npx')}' "$@"\n`)
    expect(statSync(npx).mode & 0o777).toBe(0o700)
    // Each said after what the check found, what it found before of a program not asked for now kept after them.
    expect(readFileSync(file, 'utf8')).toBe(
      'observed\t500\nsandbox\tstarts\ntool\tgit\t2.43.0\n' +
        'program\tgit\tat\t/usr/bin/git\nprogram\t/opt/tool\tat\t/opt/tool\nprogram\t/Users/me/.local/bin/git\tat\t/usr/bin/git\n' +
        `program\tnpx\tat\t${npx}\nprogram\ttool2\tmissing\nprogram\tuvx\tmissing\nprogram\tdocker\tat\t/usr/bin/docker\n`,
    )
    // The whole check keeps them.
    await checkWorker(
      { folder, current: '/r', program: '/p', agents: [] },
      machine({ has: [join(folder, 'bin', 'bwrap'), join(folder, 'bin', 'socat'), '/usr/bin/systemd-run'], read: here.read }),
    )
    expect(readFileSync(file, 'utf8')).toMatch(
      /^observed\t1000\nsandbox\tstarts\n(?:.*\n)*program\tgit\tat\t\/usr\/bin\/git\n(?:.*\n)*program\tdocker\tat\t\/usr\/bin\/docker\n$/u,
    )
  })
})
