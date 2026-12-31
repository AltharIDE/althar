import { createHash, generateKeyPairSync, sign, X509Certificate } from 'node:crypto'
import {
  chmodSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  realpathSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { createServer } from 'node:https'
import { join } from 'node:path'

import { agents, type AgentDefinition } from '@althar/provider-adapters'
import { c } from 'tar'
import { grantOnTheWire, openWorkers, workerAuthority } from '@althar/runtime/workerWorkspace'
import { Effect } from 'effect'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import { HOST_VERSION } from '../../src/workspace/workspace'
import type { CheckSystem } from '../../src/worker/workerCheck'
import { releaseIdentity } from '../../src/updates/release'
import {
  bringAgent,
  enroll,
  homeSaid,
  prepareRelease,
  shipped,
  signedInAs,
  install,
  join_,
  listAgents,
  programFolder,
  runsBeyondGuardian,
  signIn,
  update,
  withWorkerSystem,
  workerFolder,
  workerMain,
} from '../../src/setup/workerSetup'
import { temporary } from '../support'

/*
 * A worker's own setup, as the window's SSH setup and a code run it on the machine (apps/host/src/setup/workerSetup.ts),
 * with its user's service manager and its agents' sign-in checks stood in for: the release it was given made current,
 * its own key, what its workspace gave written down, its agents for any project, its services started, and a code's way to
 * the same against a workspace's real code port.
 */

const workspaceId = `home_${'1'.repeat(32)}`
const workerId = `wrk_${'2'.repeat(32)}`
let said: Array<Record<string, unknown>>
const out = (text: string) => {
  for (const line of text.split('\n')) if (line !== '') said.push(JSON.parse(line) as Record<string, unknown>)
}
let calls: Array<ReadonlyArray<string>>
/** What `systemctl list-units` lists of the units a task's work runs in. */
let busy = ''
/** A task at work: its run's unit, and its lead's agent beside it. */
const working = ['althar-agent-war_1.service loaded active running', 'althar-managed-war_1-cmd_1.service loaded active running'].join('\n')
/** Its check, stood in for: bubblewrap starts, git is there, and an agent started says its models. */
const checking: CheckSystem = {
  run: async (command) => ({ ok: true, stdout: command.endsWith('git') ? 'git version 2.43.0' : '', stderr: '' }),
  read: () => undefined,
  executable: (path) => /\/(bwrap|socat|git)$/u.test(path) && !path.includes('/usr/local/'),
  startAgent: async () => [{ id: 'gpt-6.2-sol', name: 'GPT-6.2 Sol' }],
}
let restore: () => void
let data: string
let config: string

beforeEach(() => {
  said = []
  calls = []
  busy = ''
  const root = temporary()
  data = join(root, 'data')
  config = join(root, 'config')
  process.env.XDG_DATA_HOME = data
  process.env.XDG_CONFIG_HOME = config
  restore = withWorkerSystem({
    systemctl: async (args) => {
      calls.push(args)
      // Stopped as systemd would: none of them runs after.
      if (args[0] === 'stop' && args[1] === 'althar-agent-*') busy = ''
      return args[0] === 'list-units' ? busy : ''
    },
    signedIn: async (agent) => agent.id === 'codex',
    agents: () => [
      { id: 'codex', definition: agents.codex, program: '/opt/codex' },
      { id: 'claude-code', definition: agents['claude-code'], program: '/opt/claude' },
    ],
    check: checking,
    shipped: () => ({}),
    sudo: async () => false,
    // Nothing downloaded or run of a release's own in these tests, unless one says.
    bring: async () => Promise.reject(new Error('No network in tests')),
    prepare: async () => undefined,
    starts: async () => true,
    stays: async () => true,
  })
})
afterEach(() => {
  restore()
  delete process.env.XDG_DATA_HOME
  delete process.env.XDG_CONFIG_HOME
})

/** The release its workspace names, as the worker keeps it for its updater (apps/worker's update.rs `ask`). */
const ask = (version: string, anyway = false) =>
  writeFileSync(join(data, 'althar-worker', 'update-to'), `${version}\n${anyway ? 'anyway\n' : ''}`, { mode: 0o600 })
const ARCH = process.arch === 'arm64' ? 'arm64' : 'x64'
/** Where a release's worker manifest is published: beside the workspace's, under its own tag. */
const manifestAt = (version: string) =>
  `https://github.com/AltharIDE/althar/releases/download/host-v${version}/althar-worker-linux-${ARCH}.json`

/** A release as ssh.sh unpacks it, in the worker's program folder. */
const release = (name = 'bundle-abc') => {
  const folder = join(data, 'althar-worker-program', name)
  mkdirSync(folder, { recursive: true, mode: 0o700 })
  writeFileSync(join(folder, 'althar-worker'), '#!/bin/sh\n', { mode: 0o700 })
  return folder
}
const keyOf = () => said.find((one) => one.step === 'key')?.publicKey as string
const grantFor = async (publicKey: string, workspace = workspaceId, worker = workerId) => {
  const authority = await workerAuthority(join(temporary(), 'profile'), Date.now())
  return {
    homeId: workspace,
    workerId: worker,
    authority: authority.certificate,
    certificate: authority.issue(Buffer.from(publicKey, 'base64url'), worker, Date.now()),
    serverName: 'home.althar.invalid',
    port: 6770,
    addresses: ['192.168.1.2:6770', 'studio.local:6770'],
  }
}

describe('installing a worker from its release', () => {
  it('points current at it and makes its own key once, kept private', async () => {
    const folder = release()
    await install(folder, out)
    const key = keyOf()
    expect(key).toMatch(/^[A-Za-z0-9_-]{80,}$/u)
    expect(said[0]).toMatchObject({ protocol: 1, step: 'key', state: 'done', release: HOST_VERSION })
    expect(readlinkSync(join(data, 'althar-worker-program', 'current'))).toBe(folder)
    expect(statSync(join(data, 'althar-worker', 'worker.key')).mode & 0o777).toBe(0o600)
    // Again, as Try again does: the same key, the newer release current.
    said = []
    const newer = release('bundle-def')
    await install(newer, out)
    expect(keyOf()).toBe(key)
    expect(readlinkSync(join(data, 'althar-worker-program', 'current'))).toBe(newer)
  })

  it('refuses a folder that isn’t a release in its program folder, or one with no worker', async () => {
    await expect(install(temporary(), out)).rejects.toMatchObject({ code: 'InvalidRequest' })
    const folder = release()
    chmodSync(join(folder, 'althar-worker'), 0o600)
    await expect(install(folder, out)).rejects.toMatchObject({ code: 'NoWorker' })
  })
})

describe('enrolling a worker with what its workspace gave', () => {
  it('writes it down, its agents for any project, and starts its services', async () => {
    await install(release(), out)
    await enroll(await grantFor(keyOf()), out, ['10.0.0.5:6770'])
    const folder = join(data, 'althar-worker')
    expect(readFileSync(join(folder, 'enrollment'), 'utf8').split('\n')).toEqual([
      workspaceId,
      workerId,
      'home.althar.invalid',
      '10.0.0.5:6770',
      '192.168.1.2:6770',
      'studio.local:6770',
      '',
    ])
    expect(readFileSync(join(folder, 'agents.conf'), 'utf8')).toBe(
      `${join(folder, 'workspaces')}\n*\tcodex\t${join(folder, 'agents', 'codex')}\n*\tclaude-code\t${join(folder, 'agents', 'claude-code')}\n`,
    )
    const program = readFileSync(join(folder, 'agents', 'codex'), 'utf8')
    // Their telemetry off, whatever starts them there.
    expect(program).toContain('"analytics.enabled":false')
    expect(readFileSync(join(folder, 'agents', 'claude-code'), 'utf8')).toContain("export DISABLE_TELEMETRY='1'\n")
    // The run's PATH, as the worker gives it; where none came, the worker's own, its sandbox's programs first.
    expect(program).toContain('if [ -z "${PATH:-}" ]; then PATH=')
    expect(program).toContain(`${join(folder, 'bin')}:`)
    expect(program).toContain(`:${join(data, 'althar-worker-program', 'current', 'node', 'bin')}'`)
    expect(statSync(join(folder, 'agents', 'codex')).mode & 0o777).toBe(0o700)
    expect(readFileSync(join(folder, 'signed-in'), 'utf8')).toBe('codex\n')
    const unit = readFileSync(join(config, 'systemd', 'user', 'althar-worker.service'), 'utf8')
    expect(unit).toContain(`ExecStart=${join(data, 'althar-worker-program', 'current', 'althar-worker')} serve ${folder}`)
    expect(unit).toContain('Restart=always')
    // Each start runs its check again beside it, so a fix made since is heard within seconds.
    expect(unit).toContain('ExecStartPost=-systemctl --user --no-block start althar-worker-check.service\n')
    expect(readFileSync(join(config, 'systemd', 'user', 'althar-worker-check.service'), 'utf8')).toContain(
      `Type=oneshot\nExecStart=${join(data, 'althar-worker-program', 'current', 'node', 'bin', 'node')} ${join(data, 'althar-worker-program', 'current', 'dist', 'althar-host.js')} worker check\n`,
    )
    // No timer: its workspace starts its update as it connects on another release.
    expect(existsSync(join(config, 'systemd', 'user', 'althar-worker-update.timer'))).toBe(false)
    // A release with no worker entry of its own is a workspace's: its update runs as `althar-host worker update`.
    expect(readFileSync(join(config, 'systemd', 'user', 'althar-worker-update.service'), 'utf8')).toContain(
      `${join(data, 'althar-worker-program', 'current', 'dist', 'althar-host.js')} worker update\n`,
    )
    expect(calls).toEqual([['daemon-reload'], ['enable', 'althar-worker.service'], ['restart', 'althar-worker.service']])
    expect(said.find((one) => one.step === 'start' && one.state === 'done')).toMatchObject({
      workerId,
      agents: [
        { id: 'codex', name: 'Codex', signedIn: true },
        { id: 'claude-code', name: 'Claude Code', signedIn: false },
      ],
    })
    // Then a test run: its sandbox started, and its signed-in agent started once, which said its models.
    expect(said.at(-1)).toMatchObject({
      step: 'check',
      state: 'done',
      sandbox: { starts: true },
      agents: [
        { id: 'codex', signedIn: true, started: true, models: 1 },
        { id: 'claude-code', signedIn: false, models: 0 },
      ],
    })
    // Stamped with when it saw its sandbox, so a slower check beside it never writes an older sight over it.
    expect(readFileSync(join(folder, 'readiness'), 'utf8')).toMatch(
      /^observed\t\d+\nsandbox\tstarts\ntool\tgit\t2\.43\.0\nmodel\tcodex\tgpt-6\.2-sol\tGPT-6\.2 Sol\nagent\tcodex\tstarts\n$/u,
    )
  })

  it('takes a grant as its workspace’s enrollment port answers it, the workspace’s id under homeId', async () => {
    await install(release(), out)
    const { homeId, ...granted } = await grantFor(keyOf())
    await enroll(grantOnTheWire({ workspaceId: homeId, ...granted }), out)
    expect(readFileSync(join(data, 'althar-worker', 'enrollment'), 'utf8').split('\n')[0]).toBe(workspaceId)
  })

  it('keeps what it did for another workspace apart when it joins a new one', async () => {
    await install(release(), out)
    await enroll(await grantFor(keyOf()), out)
    const folder = join(data, 'althar-worker')
    mkdirSync(join(folder, 'journal', 'runs'), { recursive: true })
    await enroll(await grantFor(keyOf(), `home_${'3'.repeat(32)}`, `wrk_${'4'.repeat(32)}`), out)
    expect(lstatSync(join(folder, `journal-${workerId}`, 'runs')).isDirectory()).toBe(true)
    expect(existsSync(join(folder, 'journal', 'runs'))).toBe(false)
  })

  it('keeps its workspace’s names at Althar’s relay, so it reaches the workspace away from its network on its first start', async () => {
    await install(release(), out)
    const relays = [
      `w-${workspaceId.slice('home_'.length)}.eu.althar-relay.net`,
      `w-${workspaceId.slice('home_'.length)}.us.althar-relay.net`,
    ]
    await enroll({ ...(await grantFor(keyOf())), relays }, out)
    expect(readFileSync(join(data, 'althar-worker', 'relays'), 'utf8')).toBe(`${relays.join('\n')}\n`)
    // A name that isn't a worker's at the relay isn't a workspace's grant.
    await expect(enroll({ ...(await grantFor(keyOf())), relays: ['evil.example.com'] }, out)).rejects.toMatchObject({
      code: 'InvalidRequest',
    })
  })

  it('refuses what isn’t a grant, or one signed for another key', async () => {
    await install(release(), out)
    await expect(enroll({ workspaceId: 'nope' }, out)).rejects.toMatchObject({ code: 'InvalidRequest' })
    const other = generateKeyPairSync('ec', { namedCurve: 'P-256' }).publicKey.export({ type: 'spki', format: 'der' })
    await expect(enroll(await grantFor(other.toString('base64url')), out)).rejects.toMatchObject({ code: 'WrongKey' })
  })
})

describe('its agents, checked again', () => {
  it('keeps who is signed in where the worker says it with its heartbeats, without starting it again', async () => {
    await install(release(), out)
    await enroll(await grantFor(keyOf()), out)
    calls = []
    restore()
    restore = withWorkerSystem({
      systemctl: async (args) => {
        calls.push(args)
        return ''
      },
      signedIn: async () => true,
      agents: () => [
        { id: 'codex', definition: agents.codex, program: '/opt/codex' },
        { id: 'claude-code', definition: agents['claude-code'], program: '/opt/claude' },
      ],
      check: checking,
      shipped: () => ({}),
    })
    await listAgents(out)
    expect(said.at(-1)).toMatchObject({ step: 'agents', state: 'done' })
    expect(readFileSync(join(data, 'althar-worker', 'signed-in'), 'utf8')).toBe('codex\nclaude-code\n')
    expect(calls).toEqual([])
  })
})

describe('a code’s way', () => {
  it('says where it joined its workspace but can’t connect on its worker port, as a firewall letting one through would', async () => {
    const root = temporary()
    const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
    mkdirSync(paths.profile, { mode: 0o700 })
    await Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const workspace = yield* openWorkers(paths, workspaceId)
          const { code } = yield* Effect.promise(() => workspace.managed!.code('laptop'))
          // Its enrollment port answers; its worker port, as its own connection makes it, doesn't.
          const stop = withWorkerSystem({
            dial: async () => Promise.reject(Object.assign(new Error('timed out'), { code: 'ETIMEDOUT' })),
            network: () => ({ addresses: ['10.0.4.17'], tailscale: false }),
          })
          try {
            yield* Effect.promise(async () => {
              await install(release(), out)
              await expect(join_(code, 'build-box', out)).rejects.toMatchObject({
                code: 'JoinedUnreachable',
                message: expect.stringMatching(
                  new RegExp(
                    `^Joined the workspace, but can’t connect to it: .*:${workspace.port} didn’t answer.* Let Althar take incoming connections on port ${workspace.port} in the workspace’s firewall, or run Tailscale on both\\. The worker keeps trying`,
                    'u',
                  ),
                ),
              })
            })
          } finally {
            stop()
          }
          // The workspace took it all the same: it is enrolled, and its service keeps trying.
          expect(workspace.workers()).toEqual([expect.objectContaining({ name: 'build-box' })])
        }),
      ),
    )
  })

  it('asks the workspace at the addresses the code gives, trusting only its authority, and enrolls', async () => {
    const root = temporary()
    const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
    mkdirSync(paths.profile, { mode: 0o700 })
    await Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const workspace = yield* openWorkers(paths, workspaceId)
          const { code } = yield* Effect.promise(() => workspace.managed!.code('laptop'))
          yield* Effect.promise(async () => {
            await install(release(), out)
            await join_(code, 'build-box', out)
          })
          expect(workspace.workers()).toEqual([expect.objectContaining({ name: 'build-box' })])
          expect(said.findLast((one) => one.step === 'start')).toMatchObject({ step: 'start', state: 'done' })
          // The address that answered goes first, on the workspace's worker port; and its own connection was made there.
          const lines = readFileSync(join(data, 'althar-worker', 'enrollment'), 'utf8').split('\n')
          expect(lines[3]).toMatch(new RegExp(`:${workspace.port}$`, 'u'))
          expect(said.at(-1)).toMatchObject({ step: 'connect', state: 'done' })
        }),
      ),
    )
  })

  it('refuses what isn’t a code, and one that expired', async () => {
    await expect(join_('althar-pairing1.abc', 'x', out)).rejects.toMatchObject({ code: 'InvalidRequest' })
    const expired = `althar-worker1.${Buffer.from(
      JSON.stringify({ workspaceId, addresses: [], port: 1, authority: '', token: 't', expiresAt: Date.now() - 1 }),
    ).toString('base64url')}`
    await expect(join_(expired, 'x', out)).rejects.toMatchObject({ code: 'Expired' })
  })
})

describe('updating itself', () => {
  const seal = (version: string, sequence: number) => {
    const pair = generateKeyPairSync('ed25519')
    const publicKey = pair.publicKey.export({ type: 'spki', format: 'pem' }).toString()
    const payload = Buffer.from(
      JSON.stringify({
        format: 1,
        version,
        sequence,
        publishedAt: new Date(Date.now() - 1000).toISOString(),
        expiresAt: new Date(Date.now() + 30 * 86_400_000).toISOString(),
        platform: 'linux',
        arch: process.arch === 'arm64' ? 'arm64' : 'x64',
        updaterProtocol: 1,
        apiVersion: 1,
        storage: 'a'.repeat(64),
        archive: { url: 'https://updates.example/release.tar.gz', sha256: 'b'.repeat(64), bytes: 100 },
        files: 6,
        unpackedBytes: 100,
      }),
    )
    const envelope = JSON.stringify({
      format: 1,
      keyId: releaseIdentity(publicKey),
      payload: payload.toString('base64url'),
      signature: sign(null, payload, pair.privateKey).toString('base64url'),
    })
    return { publicKey, envelope, pair }
  }

  it('stays as it is where its workspace names none, or the one it runs, and waits while it runs a task', async () => {
    const folder = release()
    await install(folder, out)
    const installed = seal(HOST_VERSION, 1)
    writeFileSync(join(folder, '.manifest'), installed.envelope, { mode: 0o600 })
    writeFileSync(join(folder, '.release-key'), installed.publicKey, { mode: 0o600 })
    const asked: string[] = []
    const answer = (body: string) =>
      (async (input: string) => {
        asked.push(input)
        return new Response(body)
      }) as unknown as typeof fetch
    // An older workspace names none: nothing to get, nowhere to look for one.
    await update(out, answer(installed.envelope))
    expect(said.findLast((one) => one.step === 'update')).toMatchObject({ step: 'update', state: 'current', version: HOST_VERSION })
    // While a task runs, not even its check: that starts its agents.
    const checked = said.filter((one) => one.step === 'check').length
    busy = working
    await update(out, answer(installed.envelope))
    expect(said.filter((one) => one.step === 'check')).toHaveLength(checked)
    busy = ''
    expect(asked).toEqual([])
    // A newer one, signed by the same key, named by its workspace while a task runs: it waits, and its workspace asks again.
    const [major, minor, patch] = HOST_VERSION.split('.').map(Number)
    const version = `${major}.${minor}.${(patch ?? 0) + 1}`
    const newer = JSON.parse(Buffer.from(JSON.parse(installed.envelope).payload, 'base64url').toString('utf8')) as Record<string, unknown>
    const body = Buffer.from(JSON.stringify({ ...newer, version, sequence: 2, product: 'worker' }))
    const envelope = JSON.stringify({
      format: 1,
      keyId: releaseIdentity(installed.publicKey),
      payload: body.toString('base64url'),
      signature: sign(null, body, installed.pair.privateKey).toString('base64url'),
    })
    ask(version)
    busy = working
    await update(out, answer(envelope))
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'waiting', version })
    // That release, exactly, from its own tag: no listing of releases, no feed.
    expect(asked).toEqual([manifestAt(version)])
  })

  it('knows the release it has by its manifest, not by the updater that reads it', async () => {
    const folder = release()
    await install(folder, out)
    const sealed = seal('1.2.3', 1)
    const body = Buffer.from(
      JSON.stringify({
        ...(JSON.parse(Buffer.from(JSON.parse(sealed.envelope).payload, 'base64url').toString('utf8')) as object),
        product: 'worker',
      }),
    )
    writeFileSync(
      join(folder, '.manifest'),
      JSON.stringify({
        format: 1,
        keyId: releaseIdentity(sealed.publicKey),
        payload: body.toString('base64url'),
        signature: sign(null, body, sealed.pair.privateKey).toString('base64url'),
      }),
      { mode: 0o600 },
    )
    writeFileSync(join(folder, '.release-key'), sealed.publicKey, { mode: 0o600 })
    const asked: string[] = []
    const answer = (async (input: string) => {
      asked.push(input)
      return new Response('', { status: 404 })
    }) as unknown as typeof fetch
    // The one it has: nothing to get.
    ask('1.2.3')
    await update(out, answer)
    expect(said.findLast((one) => one.step === 'update')).toMatchObject({ state: 'current' })
    expect(asked).toEqual([])
    // This updater's own release isn't the one it has: it looks for it, and says what it runs on where it isn't there.
    ask(HOST_VERSION)
    await update(out, answer)
    expect(asked).toEqual([manifestAt(HOST_VERSION)])
    expect(said.at(-1)).toMatchObject({
      state: 'failed',
      code: 'NoRelease',
      message: `Release ${HOST_VERSION} isn’t published for this worker, so it runs on 1.2.3.`,
    })
  })
})

describe('its command line', () => {
  it('says what it can’t do, as JSON, with its exit code', async () => {
    expect(await workerMain(['nonsense'], out)).toBe(64)
    expect(said.at(-1)).toMatchObject({ state: 'failed', code: 'InvalidRequest' })
    expect(await workerMain(['enroll', '--grant', Buffer.from('{}').toString('base64url')], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'enroll', state: 'failed', code: 'InvalidRequest' })
    expect(await workerMain(['install', '--program', '/nowhere'], out)).toBe(1)
    expect(await workerMain(['sign-in', '--agent', 'nobody'], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ code: 'UnknownAgent' })
  })
})

describe('a code’s way, where it doesn’t get through', () => {
  const codeOf = (fields: Record<string, unknown>) => `althar-worker1.${Buffer.from(JSON.stringify(fields)).toString('base64url')}`

  it('asks for the worker first, says the workspace couldn’t be reached, and what the workspace said where it refused', async () => {
    const root = temporary()
    const paths = { profile: join(root, 'profile'), worktrees: join(root, 'worktrees') }
    mkdirSync(paths.profile, { mode: 0o700 })
    await Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const workspace = yield* openWorkers(paths, workspaceId)
          const { code } = yield* Effect.promise(() => workspace.managed!.code('laptop'))
          const read = JSON.parse(Buffer.from(code.slice(code.indexOf('.') + 1), 'base64url').toString('utf8')) as Record<string, unknown>
          yield* Effect.promise(async () => {
            // Not installed yet: it has no key to enroll.
            await expect(join_(code, 'box', out)).rejects.toMatchObject({ code: 'NoKey' })
            await install(release(), out)
            // Nobody answers at the addresses it gives: each said with what came back, this machine's network, and what to do.
            const stop = withWorkerSystem({ network: () => ({ addresses: ['10.0.4.17'], tailscale: false }) })
            try {
              await expect(join_(codeOf({ ...read, addresses: ['127.0.0.1:1', '[::1]:1'] }), 'box', out)).rejects.toMatchObject({
                code: 'Unreachable',
                message: expect.stringMatching(
                  /^Can’t reach the workspace: 127\.0\.0\.1:1 refused the connection and \[::1\]:1 [^.]+\. This machine is on 10\.0\.4\.17, and isn’t on Tailscale\. /u,
                ),
              })
            } finally {
              stop()
            }
            // The workspace answers, and refuses a token it never made.
            await expect(join_(codeOf({ ...read, token: 'not-its-token' }), 'box', out)).rejects.toMatchObject({ code: 'Refused' })
          })
          expect(workspace.workers()).toEqual([])
        }),
      ),
    )
  })
})

describe('the release its workspace names, at its edges', () => {
  const sealed = (fields: Record<string, unknown> = {}) => {
    const pair = generateKeyPairSync('ed25519')
    const publicKey = pair.publicKey.export({ type: 'spki', format: 'pem' }).toString()
    const envelopeOf = (more: Record<string, unknown>) => {
      const payload = Buffer.from(
        JSON.stringify({
          format: 1,
          version: HOST_VERSION,
          sequence: 1,
          publishedAt: new Date(Date.now() - 1000).toISOString(),
          expiresAt: new Date(Date.now() + 30 * 86_400_000).toISOString(),
          platform: 'linux',
          arch: ARCH,
          updaterProtocol: 1,
          apiVersion: 1,
          storage: 'a'.repeat(64),
          archive: { url: 'https://updates.example/release.tar.gz', sha256: 'b'.repeat(64), bytes: 100 },
          files: 6,
          unpackedBytes: 100,
          product: 'worker',
          ...fields,
          ...more,
        }),
      )
      return JSON.stringify({
        format: 1,
        keyId: releaseIdentity(publicKey),
        payload: payload.toString('base64url'),
        signature: sign(null, payload, pair.privateKey).toString('base64url'),
      })
    }
    return { publicKey, envelope: envelopeOf({}), envelopeOf }
  }

  it('says a release that isn’t published, or isn’t the one named, and runs on as it was', async () => {
    const folder = release()
    await install(folder, out)
    const installed = sealed()
    writeFileSync(join(folder, '.manifest'), installed.envelope, { mode: 0o600 })
    writeFileSync(join(folder, '.release-key'), installed.publicKey, { mode: 0o600 })
    ask('9.0.0')
    const asked: string[] = []
    const serving = (status: number, body: string) =>
      (async (input: string) => {
        asked.push(input)
        return new Response(body, { status })
      }) as unknown as typeof fetch
    await update(out, serving(404, 'Not Found'))
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'failed', code: 'NoRelease', version: '9.0.0' })
    expect(said.at(-1)?.message).toBe(`Release 9.0.0 isn’t published for this worker, so it runs on ${HOST_VERSION}.`)
    // Signed, but another release than the one named, a workspace's, or one signed by another key: none taken.
    await update(out, serving(200, installed.envelopeOf({ version: '9.0.1' })))
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'failed', code: 'ReleaseRejected', version: '9.0.0' })
    await update(out, serving(200, installed.envelopeOf({ version: '9.0.0', product: 'host' })))
    expect(said.at(-1)).toMatchObject({ code: 'ReleaseRejected' })
    await update(out, serving(200, sealed({ version: '9.0.0' }).envelope))
    expect(said.at(-1)).toMatchObject({ code: 'ReleaseRejected' })
    expect(readlinkSync(join(data, 'althar-worker-program', 'current'))).toBe(folder)
    expect(calls).not.toContainEqual(['restart', 'althar-worker.service'])
    // A lab's releases of its own, under the address it names.
    writeFileSync(join(data, 'althar-worker', 'release-base'), 'https://lab.example/releases/\n', { mode: 0o600 })
    await update(out, serving(404, ''))
    expect(asked.at(-1)).toBe(`https://lab.example/releases/host-v9.0.0/althar-worker-linux-${ARCH}.json`)
    // What isn't a release is never asked for.
    writeFileSync(join(data, 'althar-worker', 'update-to'), '../../x\n', { mode: 0o600 })
    const before = asked.length
    await update(out, serving(404, ''))
    expect(asked).toHaveLength(before)
    expect(said.findLast((one) => one.step === 'update')).toMatchObject({ state: 'current' })
  })

  it('fails from the command line where it isn’t installed, in its own words', async () => {
    mkdirSync(join(data, 'althar-worker'), { recursive: true })
    ask('9.0.0')
    expect(await workerMain(['update'], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'failed' })
  })
})

describe('its command line, at work', () => {
  it('enrolls with the workspace first where it was set up from, by IPv4 or IPv6, and lists its agents', async () => {
    await install(release(), out)
    const grant = await grantFor(keyOf())
    const encoded = Buffer.from(JSON.stringify(grant)).toString('base64url')
    expect(await workerMain(['enroll', '--grant', encoded, '--first', 'fd00::2'], out)).toBe(0)
    expect(readFileSync(join(data, 'althar-worker', 'enrollment'), 'utf8').split('\n')[3]).toBe('[fd00::2]:6770')
    expect(await workerMain(['enroll', '--grant', encoded, '--first', '192.168.1.9'], out)).toBe(0)
    expect(readFileSync(join(data, 'althar-worker', 'enrollment'), 'utf8').split('\n')[3]).toBe('192.168.1.9:6770')
    expect(await workerMain(['enroll', '--grant', Buffer.from(JSON.stringify({ ...grant, port: 'x' })).toString('base64url')], out)).toBe(0)
    expect(await workerMain(['agents'], out)).toBe(0)
    expect(said.at(-1)).toMatchObject({ step: 'agents', state: 'done' })
    expect(await workerMain(['join', '--code', 'nonsense'], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'join', code: 'InvalidRequest' })
    expect(await workerMain(['sign-in', '--agent', 'nobody', '--way', 'device'], out)).toBe(1)
    expect(await workerMain([], out)).toBe(64)
  })
})

describe('its command line, at its edges', () => {
  it('asks to be set up again where it has no key to enroll with', async () => {
    const someone = generateKeyPairSync('ec', { namedCurve: 'P-256' })
      .publicKey.export({ type: 'spki', format: 'der' })
      .toString('base64url')
    expect(await workerMain(['enroll', '--grant', Buffer.from(JSON.stringify(await grantFor(someone))).toString('base64url')], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'enroll', state: 'failed', code: 'NoKey' })
  })

  it('says it couldn’t be set up where its service manager fails without words, and goes on where only its check can’t run', async () => {
    const machine = (systemctl: () => Promise<string>, run: CheckSystem['run']) => {
      restore()
      restore = withWorkerSystem({
        systemctl,
        signedIn: async () => false,
        agents: () => [],
        check: { ...checking, run },
        shipped: () => ({}),
        sudo: async () => false,
      })
    }
    machine(async () => Promise.reject('dbus is gone'), checking.run)
    await install(release(), out)
    const grant = Buffer.from(JSON.stringify(await grantFor(keyOf()))).toString('base64url')
    expect(await workerMain(['enroll', '--grant', grant], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'enroll', state: 'failed', code: 'Failed', message: 'The worker couldn’t be set up.' })
    machine(
      async () => '',
      async () => Promise.reject('no processes left'),
    )
    said = []
    expect(await workerMain(['enroll', '--grant', grant], out)).toBe(0)
    expect(said.at(-1)).toMatchObject({ step: 'check', state: 'failed', code: 'Failed', message: 'The check couldn’t run.' })
  })

  it('says why a signed-in agent didn’t start in its check, in its words', async () => {
    restore()
    restore = withWorkerSystem({
      systemctl: async () => '',
      signedIn: async () => true,
      agents: () => [{ id: 'codex', definition: agents.codex, program: '/opt/codex' }],
      check: { ...checking, startAgent: async () => Promise.reject(new Error('Codex’s program crashed')) },
      shipped: () => ({}),
      sudo: async () => false,
    })
    await install(release(), out)
    expect(await workerMain(['check'], out)).toBe(0)
    expect(said.at(-1)).toMatchObject({
      step: 'check',
      state: 'done',
      agents: [{ id: 'codex', signedIn: true, started: false, message: expect.any(String) }],
    })
  })

  it('says the release it is and the system it’s for, and refuses an enrollment with no grant', async () => {
    expect(await workerMain(['version'], out)).toBe(0)
    expect(said.at(-1)).toMatchObject({
      step: 'version',
      state: 'done',
      version: HOST_VERSION,
      arch: process.arch === 'arm64' ? 'arm64' : 'x64',
    })
    expect(await workerMain(['enroll'], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'enroll', state: 'failed' })
  })

  it('reads a missing flag as nothing, and says a failure that has no code of its own', async () => {
    expect(await workerMain(['install'], out)).toBe(1)
    expect(await workerMain(['join'], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'join', code: 'InvalidRequest' })
    expect(await workerMain(['sign-in'], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ code: 'UnknownAgent' })
    // Not a grant at all: what it couldn't read, with no code of its own.
    expect(await workerMain(['enroll', '--grant', Buffer.from('not json').toString('base64url')], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'enroll', state: 'failed', code: 'Failed' })
  })

  it('keeps its folders under the user’s own where nothing says otherwise', () => {
    expect(workerFolder({})).toMatch(/\.local\/share\/althar-worker$/u)
    expect(programFolder({ XDG_DATA_HOME: '/data' })).toBe('/data/althar-worker-program')
  })

  it('keeps its key when installed again', async () => {
    await install(release(), out)
    const first = keyOf()
    said = []
    await install(release('bundle-def'), out)
    expect(keyOf()).toBe(first)
  })

  it('refuses a grant with no addresses, or one it can’t use', async () => {
    await install(release(), out)
    const grant = await grantFor(keyOf())
    for (const addresses of [undefined, [], ['bad address!']])
      await expect(enroll({ ...grant, addresses }, out)).rejects.toMatchObject({ code: 'InvalidRequest' })
    await expect(enroll({ ...grant, serverName: 'Not A Name' }, out)).rejects.toMatchObject({ code: 'InvalidRequest' })
  })

  it('gives an agent’s own sign-in command to run on the worker, says one with none can’t, then what it has', async () => {
    restore()
    const { inApp: _none, ...rest } = agents.codex.signIn
    const plain: AgentDefinition = { ...agents.codex, signIn: rest }
    restore = withWorkerSystem({
      systemctl: async () => '',
      signedIn: async () => false,
      agents: () => [{ id: 'codex', definition: plain, program: '/opt/codex' }],

      check: checking,
      shipped: () => ({}),
    })
    await install(release(), out)
    // Its sign-in is its own command: what to run on the worker.
    await signIn('codex', 'device', out)
    expect(said).toEqual(
      expect.arrayContaining([expect.objectContaining({ step: 'sign-in', kind: 'terminal', command: agents.codex.signIn.login })]),
    )
    // Without one either, it says it can't.
    const none: AgentDefinition = { ...plain, signIn: { ...rest, login: '' } }
    const back = withWorkerSystem({ agents: () => [{ id: 'codex', definition: none, program: '/opt/codex' }] })
    said = []
    await signIn('codex', 'device', out)
    back()
    expect(said).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ step: 'sign-in', kind: 'failed', message: 'This agent doesn’t sign in that way on a worker.' }),
      ]),
    )
    expect(said.findLast((one) => one.step === 'agents')).toMatchObject({ step: 'agents', state: 'done' })
    // Then its check, for the agent it may have signed in.
    expect(said.at(-1)).toMatchObject({ step: 'check', state: 'done' })
  })
})

/**
 * What a worker runs now, installed from its release, and a newer release its workspace names, as its archive: what an update
 * gets, and how many times it got it.
 */
const newerRelease = async (fields: Record<string, unknown> = {}, installed: Record<string, unknown> = {}) => {
  const pair = generateKeyPairSync('ed25519')
  const publicKey = pair.publicKey.export({ type: 'spki', format: 'pem' }).toString()
  const envelopeOf = (fields: Record<string, unknown>) => {
    const payload = Buffer.from(
      JSON.stringify({
        format: 1,
        publishedAt: new Date(Date.now() - 1000).toISOString(),
        expiresAt: new Date(Date.now() + 30 * 86_400_000).toISOString(),
        platform: 'linux',
        arch: process.arch === 'arm64' ? 'arm64' : 'x64',
        updaterProtocol: 1,
        apiVersion: 1,
        storage: 'a'.repeat(64),
        ...fields,
      }),
    )
    return JSON.stringify({
      format: 1,
      keyId: releaseIdentity(publicKey),
      payload: payload.toString('base64url'),
      signature: sign(null, payload, pair.privateKey).toString('base64url'),
    })
  }
  const folder = release()
  await install(folder, out)
  writeFileSync(
    join(folder, '.manifest'),
    envelopeOf({
      version: HOST_VERSION,
      sequence: 1,
      archive: { url: 'https://updates.example/old.tar.gz', sha256: 'b'.repeat(64), bytes: 100 },
      files: 1,
      unpackedBytes: 1,
      ...installed,
    }),
    { mode: 0o600 },
  )
  writeFileSync(join(folder, '.release-key'), publicKey, { mode: 0o600 })
  const root = temporary()
  const source = join(root, 'source')
  mkdirSync(join(source, 'dist'), { recursive: true })
  writeFileSync(join(source, 'dist', 'althar-worker.js'), 'host')
  writeFileSync(join(source, 'althar-worker'), 'worker', { mode: 0o700 })
  const archive = join(root, 'release.tar.gz')
  await c({ file: archive, cwd: source, gzip: true, portable: true, noMtime: true }, ['dist', 'althar-worker'])
  const bytes = readFileSync(archive)
  const [major, minor, patch] = HOST_VERSION.split('.').map(Number)
  const version = typeof fields.version === 'string' ? fields.version : `${major}.${minor}.${(patch ?? 0) + 1}`
  const sha256 = createHash('sha256').update(bytes).digest('hex')
  const manifest = envelopeOf({
    version,
    sequence: 2,
    archive: { url: 'https://updates.example/release.tar.gz', sha256, bytes: bytes.length },
    files: 2,
    unpackedBytes: 'host'.length + 'worker'.length,
    product: 'worker',
    ...fields,
  })
  ask(version)
  let downloads = 0
  const fetcher = (async (input: string) => {
    if (input === manifestAt(version)) return new Response(manifest)
    if (!input.endsWith('.tar.gz')) return new Response('Not Found', { status: 404 })
    downloads += 1
    return new Response(bytes)
  }) as unknown as typeof fetch
  return { folder, program: join(data, 'althar-worker-program'), version, sha256, fetcher, downloads: () => downloads }
}

describe('updating itself to a newer release', () => {
  it('downloads it, checks and unpacks it, switches to it and starts again, keeping the one before', async () => {
    const pair = generateKeyPairSync('ed25519')
    const publicKey = pair.publicKey.export({ type: 'spki', format: 'pem' }).toString()
    const arch = process.arch === 'arm64' ? 'arm64' : 'x64'
    const envelopeOf = (fields: Record<string, unknown>) => {
      const payload = Buffer.from(
        JSON.stringify({
          format: 1,
          publishedAt: new Date(Date.now() - 1000).toISOString(),
          expiresAt: new Date(Date.now() + 30 * 86_400_000).toISOString(),
          platform: 'linux',
          arch,
          updaterProtocol: 1,
          apiVersion: 1,
          storage: 'a'.repeat(64),
          ...fields,
        }),
      )
      return JSON.stringify({
        format: 1,
        keyId: releaseIdentity(publicKey),
        payload: payload.toString('base64url'),
        signature: sign(null, payload, pair.privateKey).toString('base64url'),
      })
    }
    // What it runs now, and an older release beside it, which goes once the newer one is current.
    const folder = release()
    await install(folder, out)
    writeFileSync(
      join(folder, '.manifest'),
      envelopeOf({
        version: HOST_VERSION,
        sequence: 1,
        archive: { url: 'https://updates.example/old.tar.gz', sha256: 'b'.repeat(64), bytes: 100 },
        files: 1,
        unpackedBytes: 1,
      }),
      { mode: 0o600 },
    )
    writeFileSync(join(folder, '.release-key'), publicKey, { mode: 0o600 })
    release('bundle-older')
    // The newer release, as its archive.
    const root = temporary()
    const source = join(root, 'source')
    mkdirSync(join(source, 'dist'), { recursive: true })
    writeFileSync(join(source, 'dist', 'althar-worker.js'), 'host')
    writeFileSync(join(source, 'althar-worker'), 'worker', { mode: 0o700 })
    const archive = join(root, 'release.tar.gz')
    await c({ file: archive, cwd: source, gzip: true, portable: true, noMtime: true }, ['dist', 'althar-worker'])
    const bytes = readFileSync(archive)
    const [major, minor, patch] = HOST_VERSION.split('.').map(Number)
    const version = `${major}.${minor}.${(patch ?? 0) + 1}`
    const sha256 = createHash('sha256').update(bytes).digest('hex')
    const manifest = envelopeOf({
      version,
      sequence: 2,
      archive: { url: 'https://updates.example/release.tar.gz', sha256, bytes: bytes.length },
      files: 2,
      unpackedBytes: 'host'.length + 'worker'.length,
      product: 'worker',
    })
    ask(version)
    const fetcher = (async (input: string) =>
      input.endsWith('.tar.gz')
        ? new Response(bytes)
        : input === manifestAt(version)
          ? new Response(manifest)
          : new Response('Not Found', { status: 404 })) as unknown as typeof fetch
    // Its unit files from a release before this one, its hourly timer among them.
    mkdirSync(join(config, 'systemd', 'user'), { recursive: true })
    writeFileSync(join(config, 'systemd', 'user', 'althar-worker-update.timer'), '[Timer]\nOnUnitActiveSec=1h\n')
    await update(out, fetcher)
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'done', version })
    // Done with what its workspace named: the next run of its updater has nothing to move to.
    expect(existsSync(join(data, 'althar-worker', 'update-to'))).toBe(false)
    const program = join(data, 'althar-worker-program')
    expect(readlinkSync(join(program, 'current'))).toContain(`bundle-${sha256}`)
    expect(readFileSync(join(data, 'althar-worker', 'release'), 'utf8')).toBe(`${version}\n`)
    expect(calls).toEqual(expect.arrayContaining([['daemon-reload'], ['restart', 'althar-worker.service']]))
    expect(existsSync(join(program, 'bundle-abc'))).toBe(true)
    expect(existsSync(join(program, 'bundle-older'))).toBe(false)
    // A worker's own release runs its update by its own entry, through `current`.
    expect(readFileSync(join(config, 'systemd', 'user', 'althar-worker-update.service'), 'utf8')).toContain(
      `ExecStart=${join(program, 'current', 'node', 'bin', 'node')} ${join(program, 'current', 'dist', 'althar-worker.js')} update\n`,
    )
    // No timer: nothing updates it but its workspace. The old one goes at its check, which each start runs on the new release.
    await workerMain(['check'], out)
    expect(existsSync(join(config, 'systemd', 'user', 'althar-worker-update.timer'))).toBe(false)
    expect(calls).toContainEqual(['disable', '--now', 'althar-worker-update.timer'])
  })

  it('keeps a release a task started while it got, says it waits, and switches to it once free without getting it again', async () => {
    const { folder, program, version, sha256, fetcher, downloads } = await newerRelease()
    const prepared: string[] = []
    // Free as it starts; its workspace places a task there while it readies the release.
    const back = withWorkerSystem({
      prepare: async (path) => {
        prepared.push(path)
        busy = working
      },
    })
    await update(out, fetcher)
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'waiting', version })
    expect(readlinkSync(join(program, 'current'))).toBe(folder)
    expect(existsSync(join(program, `bundle-${sha256}`, 'althar-worker'))).toBe(true)
    expect(calls).not.toContainEqual(['restart', 'althar-worker.service'])
    back()
    // Still at it at the next update: nothing got, nothing switched.
    await update(out, fetcher)
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'waiting', version })
    expect(readlinkSync(join(program, 'current'))).toBe(folder)
    // Free: the release it kept, readied again for whoever signed in since, and switched to.
    busy = ''
    const again = withWorkerSystem({ prepare: async (path) => void prepared.push(path) })
    await update(out, fetcher)
    again()
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'done', version })
    expect(readlinkSync(join(program, 'current'))).toContain(`bundle-${sha256}`)
    expect(prepared.at(-1)).toBe(join(program, `bundle-${sha256}`))
    expect(downloads()).toBe(1)
    expect(calls).toContainEqual(['restart', 'althar-worker.service'])
  })

  it('doesn’t wait on a run’s unit that only holds its folder, its agent gone, and waits while one sets its folder up', async () => {
    const { program, version, sha256, fetcher } = await newerRelease()
    // A finished task's run, held open with nothing beside it: its guardian alone in its group.
    busy = 'althar-agent-war_1.service loaded active running'
    const beyond: string[] = []
    let settingUp = true
    const back = withWorkerSystem({
      runsBeyondGuardian: async (unit) => {
        beyond.push(unit)
        return settingUp
      },
    })
    // Its setup still runs under it: that's work, and the update waits.
    await update(out, fetcher)
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'waiting', version })
    expect(beyond).toContain('althar-agent-war_1.service')
    // Set up, and its agent come and gone: nothing runs, so it moves.
    settingUp = false
    await update(out, fetcher)
    back()
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'done', version })
    expect(readlinkSync(join(program, 'current'))).toContain(`bundle-${sha256}`)
    expect(calls).toContainEqual([
      'list-units',
      '--state=active',
      '--plain',
      '--no-legend',
      'althar-agent-*',
      'althar-managed-*',
      'althar-wpr_*',
    ])
  })

  it('reads a run’s unit as busy only where its group holds more than its guardian', async () => {
    const cgroups = temporary()
    const group = '/user.slice/user-1000.slice/user@1000.service/app.slice/althar-agent-war_1.service'
    mkdirSync(join(cgroups, group), { recursive: true })
    const back = withWorkerSystem({
      systemctl: async (args) => (args[0] === 'show' && args[1] === 'althar-agent-war_1.service' ? `${group}\n` : ''),
    })
    writeFileSync(join(cgroups, group, 'cgroup.procs'), '4242\n')
    expect(await runsBeyondGuardian('althar-agent-war_1.service', cgroups)).toBe(false)
    writeFileSync(join(cgroups, group, 'cgroup.procs'), '4242\n4250\n')
    expect(await runsBeyondGuardian('althar-agent-war_1.service', cgroups)).toBe(true)
    // Gone between the list and the look: no group, or none left on disk.
    expect(await runsBeyondGuardian('althar-agent-war_2.service', cgroups)).toBe(false)
    rmSync(join(cgroups, group), { recursive: true })
    expect(await runsBeyondGuardian('althar-agent-war_1.service', cgroups)).toBe(false)
    back()
  })

  it('goes back to the release before at once where the worker doesn’t stay up on the new one, and doesn’t try it again', async () => {
    const { folder, program, version, sha256, fetcher, downloads } = await newerRelease()
    const back = withWorkerSystem({ stays: async () => false })
    await update(out, fetcher)
    back()
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'failed', code: 'DidNotStart', version })
    // On the release before again, as it says it is, and started again on it.
    expect(realpathSync(join(program, 'current'))).toBe(realpathSync(folder))
    expect(readFileSync(join(data, 'althar-worker', 'release'), 'utf8')).toBe(`${HOST_VERSION}\n`)
    expect(calls.filter((one) => one[0] === 'restart')).toHaveLength(2)
    expect(existsSync(join(program, `bundle-${sha256}`))).toBe(false)
    // Not tried again: the next update holds it back, getting nothing and starting nothing.
    calls = []
    await update(out, fetcher)
    expect(said.findLast((one) => one.step === 'update')).toMatchObject({
      state: 'current',
      version: HOST_VERSION,
      held: version,
      why: 'did-not-start',
    })
    expect(downloads()).toBe(1)
    expect(calls).not.toContainEqual(['restart', 'althar-worker.service'])
  })

  it('doesn’t move to a release whose worker can’t start here, nor get it again', async () => {
    const { folder, program, version, sha256, fetcher, downloads } = await newerRelease()
    const back = withWorkerSystem({ starts: async () => false })
    await update(out, fetcher)
    back()
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'failed', code: 'DidNotStart', version })
    expect(readlinkSync(join(program, 'current'))).toBe(folder)
    expect(calls).not.toContainEqual(['restart', 'althar-worker.service'])
    expect(existsSync(join(program, `bundle-${sha256}`))).toBe(false)
    await update(out, fetcher)
    expect(said.findLast((one) => one.step === 'update')).toMatchObject({ state: 'current', held: version, why: 'did-not-start' })
    expect(downloads()).toBe(1)
  })

  it('moves to an older release where its workspace runs that one, as one release runs on both', async () => {
    const { program, sha256, fetcher } = await newerRelease({ version: '0.0.1', sequence: 1 })
    await update(out, fetcher)
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'done', version: '0.0.1' })
    expect(readlinkSync(join(program, 'current'))).toContain(`bundle-${sha256}`)
    expect(readFileSync(join(data, 'althar-worker', 'release'), 'utf8')).toBe('0.0.1\n')
  })

  it('moves on where an agent signed in here couldn’t be brought for the new release, saying which', async () => {
    const { program, version, sha256, fetcher } = await newerRelease()
    const back = withWorkerSystem({ prepare: async () => ['claude-code'] })
    await update(out, fetcher)
    back()
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'done', version, missing: ['claude-code'] })
    expect(readlinkSync(join(program, 'current'))).toContain(`bundle-${sha256}`)
  })

  it('updates anyway where the person said to: what runs here stops, and it moves now, said once', async () => {
    const { program, version, sha256, fetcher } = await newerRelease()
    busy = working
    ask(version, true)
    await update(out, fetcher)
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'done', version })
    expect(readlinkSync(join(program, 'current'))).toContain(`bundle-${sha256}`)
    // Its runs and the commands run in its tasks' folders stopped before it started again.
    const stopped = calls.findIndex((one) => one[0] === 'stop')
    expect(calls[stopped]).toEqual(['stop', 'althar-agent-*', 'althar-wpr_*'])
    expect(stopped).toBeLessThan(calls.findIndex((one) => one[0] === 'restart'))
  })

  it('moves anyway only once what runs here is seen stopped: else it runs on, on the release it has', async () => {
    const { folder, program, version, sha256, fetcher } = await newerRelease()
    const running = working
    // systemd refuses the stop, or times out.
    busy = running
    ask(version, true)
    const refused = withWorkerSystem({
      systemctl: async (args) => {
        calls.push(args)
        if (args[0] === 'stop') throw new Error('Job for althar-agent-war_1.service timed out.')
        return args[0] === 'list-units' ? busy : ''
      },
    })
    await update(out, fetcher)
    refused()
    expect(said.at(-1)).toMatchObject({
      step: 'update',
      state: 'failed',
      code: 'NotStopped',
      message: `The work running there couldn’t be stopped, so the worker runs on ${HOST_VERSION}.`,
    })
    expect(readlinkSync(join(program, 'current'))).toBe(folder)
    expect(calls).not.toContainEqual(['restart', 'althar-worker.service'])
    // It says it stopped them, but one runs still.
    calls = []
    ask(version, true)
    const survives = withWorkerSystem({
      systemctl: async (args) => {
        calls.push(args)
        return args[0] === 'list-units' ? running : ''
      },
    })
    await update(out, fetcher)
    survives()
    expect(said.at(-1)).toMatchObject({ state: 'failed', code: 'NotStopped' })
    expect(readlinkSync(join(program, 'current'))).toBe(folder)
    expect(calls).not.toContainEqual(['restart', 'althar-worker.service'])
    // Unpacked all the same, for the next time it's asked.
    expect(existsSync(join(program, `bundle-${sha256}`))).toBe(true)
  })

  it('goes back to the release before where the worker can’t be started on the new one, and says so where it can’t', async () => {
    const { folder, program, version, sha256, fetcher } = await newerRelease()
    let restarts = 0
    const failing = (fails: number) =>
      withWorkerSystem({
        systemctl: async (args) => {
          calls.push(args)
          if (args[0] === 'restart' && restarts++ < fails) throw new Error('Failed to restart althar-worker.service.')
          return args[0] === 'list-units' ? busy : ''
        },
      })
    // Its restart refused: back on the release before, started on it, and not tried again.
    let back = failing(1)
    await update(out, fetcher)
    back()
    expect(said.at(-1)).toMatchObject({
      state: 'failed',
      code: 'DidNotStart',
      message: `Release ${version} didn’t stay up on this worker, so it went back to ${HOST_VERSION}.`,
    })
    expect(realpathSync(join(program, 'current'))).toBe(realpathSync(folder))
    expect(readFileSync(join(data, 'althar-worker', 'release'), 'utf8')).toBe(`${HOST_VERSION}\n`)
    expect(existsSync(join(program, `bundle-${sha256}`))).toBe(false)
    expect(readFileSync(join(data, 'althar-worker', 'update-did-not-start'), 'utf8')).toBe(`${version}\n`)
    // Neither restart taken: pointed back all the same, and said so.
    rmSync(join(data, 'althar-worker', 'update-did-not-start'))
    ask(version)
    restarts = 0
    back = failing(2)
    await update(out, fetcher)
    back()
    expect(said.at(-1)).toMatchObject({
      code: 'DidNotStart',
      message: `Release ${version} didn’t stay up on this worker, and going back to ${HOST_VERSION} failed: run its update there.`,
    })
    expect(realpathSync(join(program, 'current'))).toBe(realpathSync(folder))
    expect(existsSync(join(program, `bundle-${sha256}`))).toBe(false)
    // Started, but its state can't be read after: back all the same.
    rmSync(join(data, 'althar-worker', 'update-did-not-start'))
    ask(version)
    const unread = withWorkerSystem({
      stays: async () => {
        throw new Error('Failed to get properties: Connection timed out')
      },
    })
    await update(out, fetcher)
    unread()
    expect(said.at(-1)).toMatchObject({
      code: 'DidNotStart',
      message: `Release ${version} didn’t stay up on this worker, so it went back to ${HOST_VERSION}.`,
    })
    expect(realpathSync(join(program, 'current'))).toBe(realpathSync(folder))
    expect(readFileSync(join(data, 'althar-worker', 'release'), 'utf8')).toBe(`${HOST_VERSION}\n`)
    expect(existsSync(join(program, `bundle-${sha256}`))).toBe(false)
  })

  it('takes anyway once: where it can’t move then, a later run waits for its tasks again', async () => {
    const { folder, program, version, fetcher } = await newerRelease()
    busy = working
    ask(version, true)
    const back = withWorkerSystem({ starts: async () => false })
    await update(out, fetcher)
    back()
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'failed', code: 'DidNotStart' })
    expect(readFileSync(join(data, 'althar-worker', 'update-to'), 'utf8')).toBe(`${version}\n`)
    expect(readlinkSync(join(program, 'current'))).toBe(folder)
    expect(calls).not.toContainEqual(['stop', 'althar-agent-*', 'althar-wpr_*'])
  })

  it('moves a worker installed from a workspace’s release to the worker’s own of the same release, and only then', async () => {
    const pair = generateKeyPairSync('ed25519')
    const publicKey = pair.publicKey.export({ type: 'spki', format: 'pem' }).toString()
    const arch = process.arch === 'arm64' ? 'arm64' : 'x64'
    const envelopeOf = (fields: Record<string, unknown>) => {
      const payload = Buffer.from(
        JSON.stringify({
          format: 1,
          version: HOST_VERSION,
          sequence: 7,
          publishedAt: new Date(Date.now() - 1000).toISOString(),
          expiresAt: new Date(Date.now() + 30 * 86_400_000).toISOString(),
          platform: 'linux',
          arch,
          updaterProtocol: 1,
          apiVersion: 1,
          storage: 'a'.repeat(64),
          files: 2,
          ...fields,
        }),
      )
      return JSON.stringify({
        format: 1,
        keyId: releaseIdentity(publicKey),
        payload: payload.toString('base64url'),
        signature: sign(null, payload, pair.privateKey).toString('base64url'),
      })
    }
    // Installed from a workspace's release, which runs its commands as `althar-host worker …`.
    const folder = release()
    mkdirSync(join(folder, 'dist'))
    writeFileSync(join(folder, 'dist', 'althar-host.js'), 'host')
    await install(folder, out)
    const workspace = envelopeOf({
      archive: { url: 'https://updates.example/host.tar.gz', sha256: 'b'.repeat(64), bytes: 100 },
      unpackedBytes: 1,
    })
    writeFileSync(join(folder, '.manifest'), workspace, { mode: 0o600 })
    writeFileSync(join(folder, '.release-key'), publicKey, { mode: 0o600 })
    const source = join(temporary(), 'source')
    mkdirSync(join(source, 'dist'), { recursive: true })
    writeFileSync(join(source, 'dist', 'althar-worker.js'), 'worker commands')
    writeFileSync(join(source, 'althar-worker'), 'worker', { mode: 0o700 })
    const archive = join(source, '..', 'worker.tar.gz')
    await c({ file: archive, cwd: source, gzip: true, portable: true, noMtime: true }, ['dist', 'althar-worker'])
    const bytes = readFileSync(archive)
    const sha256 = createHash('sha256').update(bytes).digest('hex')
    // The same release, as the worker's own: same version, same sequence.
    const own = envelopeOf({
      archive: { url: 'https://updates.example/worker.tar.gz', sha256, bytes: bytes.length },
      unpackedBytes: 'worker commands'.length + 'worker'.length,
      product: 'worker',
    })
    ask(HOST_VERSION)
    const serving = (manifest: string) =>
      (async (input: string) => (input.endsWith('.tar.gz') ? new Response(bytes) : new Response(manifest))) as unknown as typeof fetch
    // A workspace's release where the worker's is published is never taken.
    await update(out, serving(workspace))
    expect(said.findLast((one) => one.step === 'update')).toMatchObject({ state: 'failed', code: 'ReleaseRejected' })
    await update(out, serving(own))
    expect(said.at(-1)).toMatchObject({ step: 'update', state: 'done', version: HOST_VERSION })
    const program = join(data, 'althar-worker-program')
    expect(readlinkSync(join(program, 'current'))).toContain(`bundle-${sha256}`)
    expect(readFileSync(join(config, 'systemd', 'user', 'althar-worker-update.service'), 'utf8')).toContain('dist/althar-worker.js update')
    // On its own release now, the same one again is no update.
    ask(HOST_VERSION)
    await update(out, serving(own))
    expect(said.findLast((one) => one.step === 'update')).toMatchObject({ state: 'current' })
  })
})

describe('its agents and its grant, at their edges', () => {
  it('runs an agent’s own sign-in, says how it ended, then what it has', async () => {
    restore()
    const failing: AgentDefinition = {
      ...agents['claude-code'],
      signIn: {
        ...agents['claude-code'].signIn,
        inApp: { kind: 'claude-login', ways: ['browser'], run: () => ({ command: process.execPath, args: ['-e', 'process.exit(1)'] }) },
      },
    }
    restore = withWorkerSystem({
      systemctl: async () => '',
      signedIn: async () => false,
      agents: () => [{ id: 'claude-code', definition: failing, program: '/opt/claude' }],

      check: checking,
      shipped: () => ({}),
    })
    await install(release(), out)
    await signIn('claude-code', 'browser', out)
    expect(said).toEqual(expect.arrayContaining([expect.objectContaining({ step: 'sign-in', kind: 'failed' })]))
    expect(said.findLast((one) => one.step === 'agents')).toMatchObject({ step: 'agents', state: 'done' })
  })

  it('keeps an earlier enrollment’s runs apart, by its name or as before, and refuses another authority’s certificate', async () => {
    await install(release(), out)
    const grant = await grantFor(keyOf())
    mkdirSync(join(data, 'althar-worker', 'journal'), { recursive: true })
    writeFileSync(join(data, 'althar-worker', 'enrollment'), 'home_other', { mode: 0o600 })
    expect(await workerMain(['enroll', '--grant', Buffer.from(JSON.stringify(grant)).toString('base64url')], out)).toBe(0)
    expect(existsSync(join(data, 'althar-worker', 'journal-before'))).toBe(true)
    const other = await grantFor(keyOf())
    await expect(enroll({ ...grant, authority: other.authority }, out)).rejects.toMatchObject({ code: 'WrongKey' })
  })
})

describe('a workspace that answers a code oddly', () => {
  it('says the workspace refused where it gives no reason, and takes no grant without the port it answered on', async () => {
    const authority = await workerAuthority(join(temporary(), 'profile'), Date.now())
    let answer = { status: 403, body: '{}' }
    const server = createServer({ cert: authority.workspace.certificate, key: authority.workspace.key }, (_request, response) => {
      response.writeHead(answer.status, { 'content-type': 'application/json' })
      response.end(answer.body)
    })
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
    try {
      const port = (server.address() as { port: number }).port
      const code = `althar-worker1.${Buffer.from(
        JSON.stringify({
          workspaceId,
          addresses: [`127.0.0.1:${port}`],
          port,
          authority: new X509Certificate(authority.certificate).raw.toString('base64url'),
          token: 't',
          expiresAt: Date.now() + 60_000,
        }),
      ).toString('base64url')}`
      await install(release(), out)
      await expect(join_(code, 'box', out)).rejects.toMatchObject({ code: 'Refused', message: 'The workspace refused this worker.' })
      answer = { status: 200, body: '{}' }
      // It answered, with nothing a worker can join with: said as that, not as a workspace it couldn't reach.
      await expect(join_(code, 'box', out)).rejects.toMatchObject({
        code: 'Unreachable',
        message: `The workspace answered at 127.0.0.1:${port}, but this worker couldn’t join with what it said. Make a new code in Settings › Computers, then run its line.`,
      })
    } finally {
      await new Promise<void>((resolve) => server.close(() => resolve()))
    }
  })
})

describe('where its user keeps things', () => {
  it('puts its services under the user’s own config folder where nothing else says', async () => {
    const workspace = temporary()
    const was = process.env.HOME
    process.env.HOME = workspace
    delete process.env.XDG_CONFIG_HOME
    try {
      await install(release(), out)
      await enroll(await grantFor(keyOf()), out)
      expect(existsSync(join(workspace, '.config', 'systemd', 'user', 'althar-worker.service'))).toBe(true)
    } finally {
      process.env.HOME = was
    }
  })
})

describe('its check, and letting its sandbox start', () => {
  /** A machine whose bubblewrap starts only once AppArmor's rule is in, as newer Ubuntu's does. */
  const ubuntu = () => {
    let ruled = false
    const ran: string[] = []
    const system: CheckSystem = {
      ...checking,
      run: async (command, args) => {
        ran.push([command, ...args].join(' '))
        return { ok: !args.includes('--unshare-user') || ruled, stdout: '', stderr: '' }
      },
      read: (path) => (path === '/proc/sys/kernel/apparmor_restrict_unprivileged_userns' ? '1\n' : undefined),
    }
    return { system, ran, rule: () => (ruled = true) }
  }

  it('says why its sandbox can’t start and the one command that lets it, and lets it with sudo where it may', async () => {
    const machine = ubuntu()
    const sudo: string[] = []
    restore()
    restore = withWorkerSystem({
      systemctl: async () => '',
      signedIn: async () => false,
      agents: () => [],
      check: machine.system,
      shipped: () => ({}),
      sudo: async (script) => {
        sudo.push(script)
        machine.rule()
        return true
      },
    })
    await install(release(), out)
    expect(await workerMain(['check'], out)).toBe(0)
    const found = said.at(-1) as { sandbox: { starts: boolean; problem: string; fix: string } }
    expect(found).toMatchObject({ step: 'check', state: 'done', sandbox: { starts: false, problem: 'NoUserNamespaces' } })
    // Its sandbox is said as soon as it is seen, before the check's end, for Check again.
    expect(said).toContainEqual(
      expect.objectContaining({
        step: 'sandbox',
        state: 'seen',
        sandbox: { starts: false, problem: 'NoUserNamespaces', fix: found.sandbox.fix },
      }),
    )
    expect(found.sandbox.fix).toMatch(/^sudo sh -c '.*apparmor_parser -r \/etc\/apparmor\.d\/althar-worker-bwrap'$/u)
    expect(found.sandbox.fix).toContain(`profile althar-worker-bwrap ${join(data, 'althar-worker-program')}/bundle-*/**/bwrap`)
    expect(readFileSync(join(data, 'althar-worker', 'readiness'), 'utf8')).toContain('sandbox\tfails\tNoUserNamespaces\nfix\tsudo sh -c')
    said = []
    expect(await workerMain(['sandbox'], out)).toBe(0)
    // What went to sudo is the check's own script, without its `sudo sh -c` and quotes.
    expect(sudo).toEqual([found.sandbox.fix.slice("sudo sh -c '".length, -1)])
    expect(said.at(-1)).toMatchObject({ step: 'check', state: 'done', sandbox: { starts: true } })
    expect(readFileSync(join(data, 'althar-worker', 'readiness'), 'utf8')).toMatch(/^observed\t\d+\nsandbox\tstarts\n/u)
  })

  it('says so where its login can’t use sudo without a password, and leaves the command for an administrator', async () => {
    const machine = ubuntu()
    restore()
    restore = withWorkerSystem({
      systemctl: async () => '',
      signedIn: async () => false,
      agents: () => [],
      check: machine.system,
      shipped: () => ({}),
      sudo: async () => false,
    })
    await install(release(), out)
    expect(await workerMain(['sandbox'], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'sandbox', state: 'failed', code: 'NeedsAdministrator' })
    expect(readFileSync(join(data, 'althar-worker', 'readiness'), 'utf8')).toContain('fix\tsudo sh -c')
  })

  it('asks nothing of sudo where its sandbox starts, and says where nothing it knows lets it, or it still can’t', async () => {
    const asked: string[] = []
    const machine = ubuntu()
    const using = (check: CheckSystem) => {
      restore()
      restore = withWorkerSystem({
        systemctl: async () => '',
        signedIn: async () => false,
        agents: () => [],
        check,
        shipped: () => ({}),
        // It may, but what it runs changes nothing.
        sudo: async (script) => {
          asked.push(script)
          return true
        },
      })
    }
    await install(release(), out)
    using(checking)
    expect(await workerMain(['sandbox'], out)).toBe(0)
    expect(asked).toEqual([])
    using({ ...checking, executable: () => false })
    expect(await workerMain(['sandbox'], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'sandbox', state: 'failed', code: 'SandboxUnfixable' })
    using(machine.system)
    expect(await workerMain(['sandbox'], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'sandbox', state: 'failed', code: 'SandboxStillFails' })
    expect(asked).toHaveLength(1)
  })

  it('links what the release ships for the sandbox through current, and only what it ships', async () => {
    restore()
    restore = withWorkerSystem({
      systemctl: async () => '',
      signedIn: async () => false,
      agents: () => [],
      check: checking,
      shipped: (running) => ({ bwrap: join(running, 'tools', 'bin', 'bwrap'), rg: undefined, socat: '/opt/socat' }),
      sudo: async () => false,
    })
    await install(release(), out)
    await enroll(await grantFor(keyOf()), out)
    const bin = join(data, 'althar-worker', 'bin')
    expect(readlinkSync(join(bin, 'bwrap'))).toBe(join(data, 'althar-worker-program', 'current', 'tools', 'bin', 'bwrap'))
    expect(readlinkSync(join(bin, 'socat'))).toBe('/opt/socat')
    expect(existsSync(join(bin, 'rg'))).toBe(false)
  })

  it('installs only the tools a worker installs itself, saying why not in a plain line', async () => {
    const lines: string[] = []
    expect(await workerMain(['tools', 'cargo@1'], (text) => lines.push(text))).toBe(1)
    expect(lines.join('')).toBe('cargo@1 isn’t a tool a worker installs.\n')
  })
})

describe('its agents, every one Althar runs', () => {
  /** Codex not on the worker yet, which Althar downloads; Junie not either, which it can't; Claude Code there already. */
  const agentsHere = (codex: { installed: boolean }) => ({
    agents: () => [
      {
        id: 'codex' as const,
        definition: agents.codex,
        program: '/home/w/.local/share/althar-worker/programs/codex/current/vendor/x/bin/codex',
        installed: codex.installed,
        downloadable: true,
      },
      {
        id: 'junie' as const,
        definition: agents.junie,
        program: 'junie',
        installed: false,
        downloadable: false,
        guide: 'https://junie.example/install',
      },
      { id: 'claude-code' as const, definition: agents['claude-code'], program: '/opt/claude', installed: true, downloadable: true },
    ],
  })

  it('launches each, there or not yet, so the workspace sees every one, and says which it has', async () => {
    const back = withWorkerSystem(agentsHere({ installed: false }))
    try {
      await install(release(), out)
      await enroll(await grantFor(keyOf()), out)
      const conf = readFileSync(join(data, 'althar-worker', 'agents.conf'), 'utf8')
      for (const id of ['codex', 'junie', 'claude-code']) expect(conf).toContain(`\t${id}\t`)
      await listAgents(out)
      expect(said.at(-1)).toMatchObject({
        step: 'agents',
        agents: [
          { id: 'codex', installed: false, downloadable: true, signedIn: false },
          { id: 'junie', installed: false, downloadable: false, signedIn: false },
          { id: 'claude-code', installed: true, downloadable: true },
        ],
      })
    } finally {
      back()
    }
  })

  it('counts one that can’t say whether it’s signed in as signed in once its check started it, and not once it doesn’t', async () => {
    let starts = true
    const back = withWorkerSystem({
      agents: () => [{ id: 'copilot' as const, definition: agents.copilot, program: '/opt/copilot', installed: true, downloadable: true }],
      signedIn: async () => 'unknown',
      check: {
        ...checking,
        startAgent: async () => (starts ? [{ id: 'gpt-6.2-sol', name: 'GPT-6.2 Sol' }] : Promise.reject(new Error('Not signed in'))),
      },
    })
    try {
      await install(release(), out)
      await listAgents(out)
      expect(said.at(-1)).toMatchObject({ agents: [{ id: 'copilot', signedIn: false }] })
      // Its sign-in is its own command, which the window gives to run on the worker.
      expect(said.at(-1)).toMatchObject({ agents: [{ login: agents.copilot.signIn.login }] })
      expect(await workerMain(['check'], out)).toBe(0)
      expect(said.at(-1)).toMatchObject({ step: 'check', agents: [{ id: 'copilot', signedIn: true, started: true, models: 1 }] })
      expect(readFileSync(join(data, 'althar-worker', 'signed-in'), 'utf8')).toBe('copilot\n')
      await listAgents(out)
      expect(said.at(-1)).toMatchObject({ agents: [{ id: 'copilot', signedIn: true }] })
      starts = false
      await workerMain(['check'], out)
      expect(said.at(-1)).toMatchObject({ step: 'check', agents: [{ id: 'copilot', signedIn: false, started: false }] })
      expect(readFileSync(join(data, 'althar-worker', 'signed-in'), 'utf8')).toBe('')
    } finally {
      back()
    }
  })

  it('brings an agent’s program with its sign-in, saying the download, and launches it there', async () => {
    const codex = { installed: false }
    const brought: Array<{ id: string; releases: ReadonlyArray<string> }> = []
    const back = withWorkerSystem({
      ...agentsHere(codex),
      bring: async (id, releases, progress) => {
        brought.push({ id, releases })
        progress?.(50, 100)
        codex.installed = true
        return 'downloaded'
      },
    })
    try {
      const folder = release()
      await install(folder, out)
      said = []
      await bringAgent('codex', out)
      // From the releases here, the one it runs first.
      expect(brought).toEqual([{ id: 'codex', releases: [realpathSync(folder)] }])
      expect(said.filter((one) => one.step === 'sign-in').map((one) => one.kind)).toEqual(['getting', 'getting', 'got'])
      expect(said.find((one) => one.kind === 'getting' && one.bytes === 50)).toMatchObject({ name: 'Codex', totalBytes: 100 })
      expect(readFileSync(join(data, 'althar-worker', 'agents.conf'), 'utf8')).toContain('\tcodex\t')
      // There now: nothing brought again.
      await bringAgent('codex', out)
      expect(brought).toHaveLength(1)
    } finally {
      back()
    }
  })

  it('says one Althar can’t download is the person’s to install there, and what stopped a download in its words', async () => {
    const back = withWorkerSystem({
      ...agentsHere({ installed: false }),
      bring: async () =>
        Promise.reject(Object.assign(new Error('raw'), { summary: 'Codex needs 700 MB free on this computer to download.' })),
    })
    try {
      await install(release(), out)
      await expect(bringAgent('junie', out)).rejects.toMatchObject({
        code: 'NotInstalled',
        step: 'sign-in',
        message: expect.stringContaining('https://junie.example/install'),
      })
      await expect(bringAgent('codex', out)).rejects.toMatchObject({
        code: 'CannotDownload',
        step: 'sign-in',
        message: 'Codex needs 700 MB free on this computer to download.',
      })
      // Through the command line, said in the sign-in.
      expect(await workerMain(['sign-in', '--agent', 'codex', '--way', 'device'], out)).toBe(1)
      expect(said.at(-1)).toMatchObject({ step: 'sign-in', state: 'failed', code: 'CannotDownload' })
      // No agent of that name: nothing to bring.
      said = []
      await bringAgent('gemini', out)
      expect(said).toEqual([])
    } finally {
      back()
    }
  })

  it('lists every agent Althar runs as the worker has them, with its maker’s page where Althar can’t bring it', () => {
    const listed = shipped(release('bundle-plain'))
    expect(listed.map((agent) => agent.id)).toEqual(expect.arrayContaining(['claude-code', 'codex', 'opencode', 'junie']))
    const junie = listed.find((agent) => agent.id === 'junie')
    expect(junie).toMatchObject({ downloadable: false, guide: expect.stringMatching(/^https:\/\//u) })
    // Where it isn't there yet, its program is named as its launch names it.
    expect(junie?.program).toBe('junie')
    expect(listed.find((agent) => agent.id === 'codex')).toMatchObject({ downloadable: true })
  })

  it('reads a sign-in check as signed in, out, or unknown, and gives a command with its home said as ~', () => {
    expect([signedInAs('signed_in'), signedInAs('signed_out'), signedInAs('unknown'), signedInAs('error')]).toEqual([
      true,
      false,
      'unknown',
      false,
    ])
    expect(homeSaid('/home/w/.local/share/althar-worker/programs/opencode/current/opencode auth login', '/home/w')).toBe(
      '~/.local/share/althar-worker/programs/opencode/current/opencode auth login',
    )
    expect(homeSaid('opencode auth login', '/home/w')).toBe('opencode auth login')
    expect(homeSaid('/home/wx/opencode', '/home/w')).toBe('/home/wx/opencode')
  })

  it('readies a release by its own commands and Node, and a release from before as it is', async () => {
    const before = temporary()
    await prepareRelease(before)
    const ready = temporary()
    mkdirSync(join(ready, 'dist'), { recursive: true })
    mkdirSync(join(ready, 'node', 'bin'), { recursive: true })
    writeFileSync(join(ready, 'dist', 'althar-worker.js'), '')
    const asked = join(ready, 'asked')
    writeFileSync(join(ready, 'node', 'bin', 'node'), `#!/bin/sh\nprintf '%s' "$2" > '${asked}'\n`, { mode: 0o700 })
    await prepareRelease(ready)
    expect(readFileSync(asked, 'utf8')).toBe('prepare')
    // The agents it couldn't bring, said one a line, whether it ends well, as it does now, or fails, as releases before did.
    const failedLine = JSON.stringify({ protocol: 1, step: 'prepare', state: 'failed', agent: 'codex', code: 'CannotDownload' })
    writeFileSync(join(ready, 'node', 'bin', 'node'), `#!/bin/sh\necho '${failedLine}'\n`, { mode: 0o700 })
    expect(await prepareRelease(ready)).toEqual(['codex'])
    writeFileSync(join(ready, 'node', 'bin', 'node'), `#!/bin/sh\necho '${failedLine}'\nexit 1\n`, { mode: 0o700 })
    expect(await prepareRelease(ready)).toEqual(['codex'])
    // One that couldn't run at all.
    writeFileSync(join(ready, 'node', 'bin', 'node'), '#!/bin/sh\nexit 1\n', { mode: 0o700 })
    await expect(prepareRelease(ready)).rejects.toThrow()
  })

  it('says a download’s progress at most once a second, and a failure without words of its own plainly', async () => {
    const steps: number[] = []
    const back = withWorkerSystem({
      agents: () => [
        { id: 'codex' as const, definition: agents.codex, program: '/x/codex', installed: false, downloadable: true },
        { id: 'junie' as const, definition: agents.junie, program: 'junie', installed: false, downloadable: false },
      ],
      bring: async (_id, _releases, progress) => {
        progress?.(10, 100)
        progress?.(20, 100)
        progress?.(30, undefined)
        throw 'npm went away'
      },
    })
    try {
      await install(release(), out)
      said = []
      await expect(bringAgent('codex', out)).rejects.toMatchObject({ message: 'Its program couldn’t be brought onto this worker.' })
      for (const one of said) if (one.kind === 'getting' && typeof one.bytes === 'number') steps.push(one.bytes)
      // The start, then the first of those within a second.
      expect(steps).toEqual([0, 10])
      // One with no maker's page to give.
      await expect(bringAgent('junie', out)).rejects.toMatchObject({ code: 'NotInstalled', message: expect.not.stringContaining('(') })
      const plain = withWorkerSystem({ bring: async () => Promise.reject(new Error('socket hang up')) })
      await expect(bringAgent('codex', out)).rejects.toMatchObject({ message: 'socket hang up' })
      plain()
    } finally {
      back()
    }
  })

  it('brings a program with no release here to lend it, where none is current yet', async () => {
    const asked: Array<ReadonlyArray<string>> = []
    const back = withWorkerSystem({
      agents: () => [{ id: 'codex' as const, definition: agents.codex, program: '/x/codex', installed: false, downloadable: true }],
      bring: async (_id, releases) => {
        asked.push(releases)
        return 'downloaded'
      },
    })
    try {
      await bringAgent('codex', out)
      expect(asked).toEqual([[]])
    } finally {
      back()
    }
  })

  it('installs a program requested by the workspace and starts it in the worker check', async () => {
    const codex = { installed: false }
    const started: string[] = []
    const back = withWorkerSystem({
      ...agentsHere(codex),
      bring: async (id) => {
        codex.installed = id === 'codex'
        return 'downloaded'
      },
      signedIn: async (definition) => (definition.id === 'codex' ? 'unknown' : false),
      check: {
        ...checking,
        startAgent: async (definition) => {
          started.push(definition.id)
          return [{ id: 'gpt', name: 'GPT' }]
        },
      },
    })
    try {
      await install(release(), out)
      expect(await workerMain(['check', '--agents', 'codex'], out)).toBe(0)
      expect(codex.installed).toBe(true)
      expect(started).toEqual(['codex'])
      expect(readFileSync(join(data, 'althar-worker', 'readiness'), 'utf8')).toContain('agent\tcodex\tstarts')
      expect(readFileSync(join(data, 'althar-worker', 'signed-in'), 'utf8')).toBe('codex\n')
    } finally {
      back()
    }
  })

  it('fails the workspace’s check where an agent signed in here couldn’t start, but not for one that can’t say it is', async () => {
    let signedIn: boolean | 'unknown' = true
    const back = withWorkerSystem({
      agents: () => [{ id: 'codex' as const, definition: agents.codex, program: '/opt/codex', installed: true, downloadable: true }],
      signedIn: async () => signedIn,
      check: { ...checking, startAgent: async () => Promise.reject(new Error('Not logged in.')) },
    })
    try {
      await install(release(), out)
      // Signed in, yet it couldn't start: the worker checks again before long, with its words said meanwhile.
      expect(await workerMain(['check', '--agents', 'codex'], out)).toBe(1)
      expect(said.at(-1)).toMatchObject({
        step: 'check',
        agents: [{ id: 'codex', signedIn: true, started: false, message: 'Not logged in.' }],
      })
      expect(readFileSync(join(data, 'althar-worker', 'readiness'), 'utf8')).toContain('agent\tcodex\tfails\tNot logged in.')
      // One that can't say whether it's signed in isn't, where it doesn't start: nothing to check again for.
      signedIn = 'unknown'
      expect(await workerMain(['check', '--agents', 'codex'], out)).toBe(0)
      // Asked by no workspace, the check says what it found, and succeeds.
      signedIn = true
      expect(await workerMain(['check'], out)).toBe(0)
    } finally {
      back()
    }
  })

  it('readies the programs of the agents signed in here, and says one it couldn’t', async () => {
    const codex = { installed: false }
    let fails = false
    const back = withWorkerSystem({
      ...agentsHere(codex),
      bring: async (id) => {
        if (fails) throw Object.assign(new Error('raw'), { summary: 'npm couldn’t be reached.' })
        codex.installed = id === 'codex'
        return 'adopted'
      },
    })
    try {
      await install(release(), out)
      writeFileSync(join(data, 'althar-worker', 'signed-in'), 'codex\njunie\nclaude-code\n', { mode: 0o600 })
      expect(await workerMain(['prepare'], out)).toBe(0)
      // Codex brought; Junie isn't Althar's to bring; Claude Code is there.
      expect(said.filter((one) => one.step === 'prepare')).toEqual([
        { protocol: 1, step: 'prepare', state: 'started', agent: 'codex' },
        { protocol: 1, step: 'prepare', state: 'done', agent: 'codex', how: 'adopted' },
      ])
      codex.installed = false
      fails = true
      said = []
      // Said, and no failure of the command's: the updater moves without it, and the check brings it later.
      expect(await workerMain(['prepare'], out)).toBe(0)
      expect(said.at(-1)).toMatchObject({ step: 'prepare', state: 'failed', agent: 'codex', message: 'npm couldn’t be reached.' })
    } finally {
      back()
    }
  })

  it('moves to a release by its base once its own commands readied the agents signed in here, and stays where they couldn’t', async () => {
    const pair = generateKeyPairSync('ed25519')
    const publicKey = pair.publicKey.export({ type: 'spki', format: 'pem' }).toString()
    const signedBy = (fields: Record<string, unknown>) => {
      const payload = Buffer.from(
        JSON.stringify({
          format: 1,
          publishedAt: new Date(Date.now() - 1000).toISOString(),
          expiresAt: new Date(Date.now() + 30 * 86_400_000).toISOString(),
          platform: 'linux',
          arch: process.arch === 'arm64' ? 'arm64' : 'x64',
          updaterProtocol: 1,
          apiVersion: 1,
          storage: 'a'.repeat(64),
          ...fields,
        }),
      )
      return JSON.stringify({
        format: 1,
        keyId: releaseIdentity(publicKey),
        payload: payload.toString('base64url'),
        signature: sign(null, payload, pair.privateKey).toString('base64url'),
      })
    }
    const folder = release()
    await install(folder, out)
    writeFileSync(
      join(folder, '.manifest'),
      signedBy({
        version: HOST_VERSION,
        sequence: 1,
        archive: { url: 'https://u.example/old.tar.gz', sha256: 'b'.repeat(64), bytes: 9 },
        files: 1,
        unpackedBytes: 1,
      }),
      { mode: 0o600 },
    )
    writeFileSync(join(folder, '.release-key'), publicKey, { mode: 0o600 })
    // The newer release's base: its commands and native program, no agent's.
    const source = join(temporary(), 'source')
    mkdirSync(join(source, 'dist'), { recursive: true })
    writeFileSync(join(source, 'dist', 'althar-worker.js'), 'worker commands')
    writeFileSync(join(source, 'althar-worker'), 'worker', { mode: 0o700 })
    const archive = join(source, '..', 'base.tar.gz')
    await c({ file: archive, cwd: source, gzip: true, portable: true, noMtime: true }, ['dist', 'althar-worker'])
    const bytes = readFileSync(archive)
    const sha256 = createHash('sha256').update(bytes).digest('hex')
    const [major, minor, patch] = HOST_VERSION.split('.').map(Number)
    const version = `${major}.${minor}.${(patch ?? 0) + 1}`
    const manifest = signedBy({
      version,
      sequence: 2,
      product: 'worker',
      base: {
        url: 'https://u.example/base.tar.gz',
        sha256,
        bytes: bytes.length,
        files: 2,
        unpackedBytes: 'worker commands'.length + 'worker'.length,
      },
      archive: { url: 'https://u.example/whole.tar.gz', sha256: 'c'.repeat(64), bytes: 1000 },
      files: 9,
      unpackedBytes: 1000,
    })
    ask(version)
    const asked: string[] = []
    const fetcher = (async (input: string) => {
      asked.push(input)
      return input.endsWith('base.tar.gz') ? new Response(bytes) : new Response(manifest)
    }) as unknown as typeof fetch
    const readied: string[] = []
    let ready = false
    const back = withWorkerSystem({
      prepare: async (unpacked) => {
        readied.push(readFileSync(join(unpacked, 'dist', 'althar-worker.js'), 'utf8'))
        if (!ready) throw new Error('npm couldn’t be reached')
      },
    })
    try {
      await update(out, fetcher)
      expect(said.at(-1)).toMatchObject({ step: 'update', state: 'failed', code: 'NotReady', version })
      // Not moved: it runs on as it was, with nothing of the new one left.
      expect(readlinkSync(join(data, 'althar-worker-program', 'current'))).toBe(folder)
      expect(readdirSync(join(data, 'althar-worker-program')).filter((name) => name.startsWith('.'))).toEqual([])
      ready = true
      await update(out, fetcher)
      expect(said.at(-1)).toMatchObject({ step: 'update', state: 'done', version })
      expect(readlinkSync(join(data, 'althar-worker-program', 'current'))).toBe(join(data, 'althar-worker-program', `bundle-${sha256}`))
      // The new release's own commands readied it, and the whole archive was never asked for.
      expect(readied).toEqual(['worker commands', 'worker commands'])
      expect(asked).not.toContain('https://u.example/whole.tar.gz')
    } finally {
      back()
    }
  })
})

describe('whether it reaches its workspace', () => {
  const enrolledAt = (addresses: ReadonlyArray<string>) => {
    const folder = join(data, 'althar-worker')
    mkdirSync(folder, { recursive: true, mode: 0o700 })
    writeFileSync(join(folder, 'enrollment'), [workspaceId, workerId, 'home.althar.invalid', ...addresses, ''].join('\n'), { mode: 0o600 })
  }

  it('tries each address it was given and says what came back, with its own network', async () => {
    enrolledAt(['192.168.1.24:6770', '100.88.12.7:6770'])
    const stop = withWorkerSystem({
      dial: async (host) => {
        if (host === '192.168.1.24') throw Object.assign(new Error('timed out'), { code: 'ETIMEDOUT' })
      },
      network: () => ({ addresses: ['10.0.4.17'], tailscale: true }),
    })
    try {
      expect(await workerMain(['reach'], out)).toBe(0)
    } finally {
      stop()
    }
    expect(said.at(-1)).toEqual({
      protocol: 1,
      step: 'reach',
      state: 'done',
      tried: [
        { address: '192.168.1.24:6770', result: 'no-answer' },
        { address: '100.88.12.7:6770', result: 'answered' },
      ],
      own: { addresses: ['10.0.4.17'], tailscale: true },
    })
  })

  it('gives it the addresses its workspace has now first, and starts its service where it isn’t running, never again where it is', async () => {
    enrolledAt(['192.168.1.24:6770'])
    const stop = withWorkerSystem({ dial: async () => undefined, network: () => ({ addresses: ['10.0.4.17'], tailscale: true }) })
    try {
      expect(await workerMain(['reach', '--add', '100.88.12.7:6770', '192.168.1.24:6770', 'bad;one'], out)).toBe(0)
    } finally {
      stop()
    }
    const lines = readFileSync(join(data, 'althar-worker', 'enrollment'), 'utf8').split('\n')
    expect(lines.slice(3, 5)).toEqual(['100.88.12.7:6770', '192.168.1.24:6770'])
    expect(said.at(-1)).toMatchObject({ step: 'reach', refreshed: true, tried: [{ result: 'answered' }, { result: 'answered' }] })
    // It reads them as it tries its workspace next: one running, perhaps holding runs it kept going, isn't started again.
    expect(calls).toContainEqual(['start', 'althar-worker.service'])
    expect(calls).not.toContainEqual(['restart', 'althar-worker.service'])
    // The same again changes nothing, and starts nothing.
    calls = []
    const again = withWorkerSystem({ dial: async () => undefined, network: () => ({ addresses: [], tailscale: false }) })
    try {
      expect(await workerMain(['reach', '--add', '100.88.12.7:6770'], out)).toBe(0)
    } finally {
      again()
    }
    expect(said.at(-1)).not.toHaveProperty('refreshed')
    expect(calls).toEqual([])
  })

  it('tries, writes and starts nothing where it is enrolled as another worker now, as with another workspace', async () => {
    enrolledAt(['10.9.9.9:6770'])
    const stop = withWorkerSystem({ dial: async () => undefined, network: () => ({ addresses: [], tailscale: false }) })
    try {
      const other = `wrk_${'e'.repeat(32)}`
      expect(await workerMain(['reach', '--worker', other, '--add', '192.168.1.24:6770'], out)).toBe(1)
      expect(said.at(-1)).toMatchObject({ step: 'reach', state: 'failed', code: 'OtherEnrollment' })
      expect(
        readFileSync(join(data, 'althar-worker', 'enrollment'), 'utf8')
          .split('\n')
          .slice(3, 4),
      ).toEqual(['10.9.9.9:6770'])
      expect(calls).toEqual([])
      // Asked about the worker it is, it goes on.
      expect(await workerMain(['reach', '--worker', workerId], out)).toBe(0)
      expect(await workerMain(['reach', '--worker', 'not-a-worker'], out)).toBe(1)
      expect(said.at(-1)).toMatchObject({ code: 'InvalidRequest' })
    } finally {
      stop()
    }
  })

  it('says it isn’t enrolled where it has no workspace to reach', async () => {
    expect(await workerMain(['reach'], out)).toBe(1)
    expect(said.at(-1)).toMatchObject({ step: 'reach', state: 'failed', code: 'NotEnrolled' })
  })

  it('says a code’s failure as a plain line too, for the terminal it runs in', async () => {
    const plain: string[] = []
    expect(await workerMain(['join', '--code', 'nonsense'], out, (text) => plain.push(text))).toBe(1)
    expect(plain).toEqual(['\nThat isn’t a worker code. Copy it again from Settings › Computers.\n'])
    expect(await workerMain(['reach'], out, (text) => plain.push(text))).toBe(1)
    expect(plain).toHaveLength(1)
  })
})
