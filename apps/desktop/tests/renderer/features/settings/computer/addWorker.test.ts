import { describe, expect, it } from 'vitest'

import { type WorkspaceWorker, workerName } from '@althar/contracts'

import {
  checkedLine,
  checkProblem,
  codeView,
  connectOf,
  problemOf,
  setupView,
  sshTargetOf,
  unavailableOf,
} from '../../../../../src/renderer/features/settings/computer/useAddWorker'
import {
  computerWorkerOf,
  failedStartsOf,
  loadWorkerOf,
  mibOf,
  workerKindOf,
  workerStateOf,
} from '../../../../../src/renderer/shared/computers/useWorkers'

describe('adding a worker, in words', () => {
  it('reads an address as it would be typed after ssh, with a port', () => {
    expect(sshTargetOf('ssh build@box:2222')).toEqual({ target: 'build@box', port: 2222 })
    expect(sshTargetOf('box')).toEqual({ target: 'box' })
    expect(sshTargetOf('box:70000')).toBeNull()
    expect(sshTargetOf('not an address')).toBeNull()
  })

  it('stops a login that doesn’t linger with the line for its administrator, and tries again once it has run', () => {
    const setup = { name: 'box', target: { target: 'build@box' } }
    expect(problemOf('LingerOff', setup, 'sudo loginctl enable-linger -- build')).toEqual({
      title: 'box would stop the worker whenever you log out.',
      body: 'Its login can’t keep services running on its own. Have its administrator run this, then try again:',
      command: 'sudo loginctl enable-linger -- build',
      retry: true,
    })
    expect(problemOf('NoRelease', setup).retry).toBe(false)
    expect(problemOf('AuthFailed', setup).command).toBe('ssh build@box')
  })
})

describe('where adding a worker stopped, in words', () => {
  const setup = { name: 'box', target: { target: 'build@box' } }

  it('says each stop, whether trying again can help, and what it said where it said anything', () => {
    const codes = [
      'Unreachable',
      'HostKeyChanged',
      'UnsupportedOS',
      'UnsupportedArchitecture',
      'NoSystemd',
      'NoUserManager',
      'NotEnoughDisk',
      'ReleaseRejected',
      'AccountConflict',
      'NoPublicKey',
      'Stopped',
    ]
    for (const code of codes) expect(problemOf(code, setup).title.length).toBeGreaterThan(0)
    expect(problemOf('HostKeyChanged', setup).command).toBe('ssh-keygen -R box')
    expect(problemOf('UnsupportedOS', setup).retry).toBe(false)
    expect(problemOf('NoUserManager', setup).retry).toBe(false)
    expect(problemOf('AccountConflict', setup).retry).toBe(false)
    // SSH's and the worker's own words go to main.log: the window says a short line.
    expect(problemOf('CannotDownload', setup, 'curl: (6) Could not resolve host: github.com').body).toBeUndefined()
    expect(problemOf('UploadFailed', setup).body).toBeUndefined()
    expect(problemOf('LingerOff', setup).command).toBeUndefined()
    expect(problemOf('WorkerNotAdded', setup, 'The workspace is busy.').title).toBe('The workspace is busy.')
    expect(problemOf('WorkerNotAdded', setup).title).toBe('The workspace couldn’t sign the worker’s key.')
    expect(problemOf('Whatever', setup, 'it broke').body).toBeUndefined()
    expect(problemOf('Whatever', setup).body).toBeUndefined()
  })

  it('says plainly where no release can add a worker, the newest it found, and to check again', () => {
    expect(problemOf('NoWorkerRelease', setup, '0.1.0')).toEqual({
      title: 'There’s no Althar release with workers yet.',
      body: 'The newest host release, 0.1.0, came before workers. Check again once a newer one is out.',
      retry: true,
    })
    expect(problemOf('NoWorker', setup).title).toBe('There’s no Althar release with workers yet.')
    expect(problemOf('NoWorker', { ...setup, version: '0.1.0' }, 'This release carries no worker.').body).toBe(
      'The newest host release, 0.1.0, came before workers. Check again once a newer one is out.',
    )
    expect(unavailableOf({ kind: 'none', newest: '0.1.0' })?.title).toBe('There’s no Althar release with workers yet.')
    expect(unavailableOf({ kind: 'none', newest: null })?.body).toBe('No host release is published. Check again once one is out.')
    expect(unavailableOf({ kind: 'ready', version: '0.2.0', base: 'https://x' })).toBeNull()
    expect(unavailableOf(null)).toBeNull()
  })

  it('draws a setup as the dialog has it: its progress, its host key and where it stopped', () => {
    const base = { name: 'box', target: { target: 'box' }, phase: 'running' as const, at: 2, log: [] }
    expect(setupView(base)).toMatchObject({ name: 'box', at: 2, progress: undefined, hostKey: undefined, problem: undefined })
    expect(setupView({ ...base, progress: { bytes: 0, total: 0 } }).progress).toEqual({ fraction: 0, megabytes: 0, sending: false })
    expect(setupView({ ...base, progress: { bytes: 1_048_576, total: 2_097_152 }, sending: true }).progress).toEqual({
      fraction: 0.5,
      megabytes: 2,
      sending: true,
    })
    expect(setupView({ ...base, hostKey: { host: 'box', type: 'RSA', fingerprint: 'SHA256:x' } }).hostKey).toEqual({
      fingerprint: 'SHA256:x',
      type: 'RSA',
    })
    expect(setupView({ ...base, phase: 'failed', problem: { code: 'Unreachable' } }).problem?.retry).toBe(true)
  })
})

describe('what a worker’s check found, in words', () => {
  const claude = { id: 'claude-code', name: 'Claude Code', signedIn: true }
  const codex = { id: 'codex', name: 'Codex', signedIn: true }
  const starts = { starts: true } as const
  const fails = (problem: string, fix?: string) => ({ starts: false, problem, ...(fix === undefined ? {} : { fix }) }) as const

  it('says what started where nothing stops a task', () => {
    expect(checkedLine({ sandbox: starts, agents: [] })).toBe('Its sandbox starts. Sign its agents in on its sheet.')
    expect(checkedLine({ sandbox: starts, agents: [{ ...claude, started: true }] })).toBe('Its sandbox starts, and Claude Code started.')
    expect(
      checkedLine({
        sandbox: starts,
        agents: [
          { ...claude, started: true },
          { ...codex, started: true },
        ],
      }),
    ).toBe('Its sandbox starts, and Claude Code and Codex started.')
    expect(checkProblem({ sandbox: starts, agents: [{ ...claude, started: true }] }, 'box')).toBeUndefined()
  })

  it('says why its sandbox can’t start, what lets it, and where sudo couldn’t or didn’t', () => {
    const fix = 'sudo sh -c x'
    expect(checkProblem({ sandbox: fails('NoUserNamespaces', fix), agents: [] }, 'box')).toEqual({
      title: 'Its agents’ sandbox can’t start on box.',
      body: 'This Linux lets only programs it names make the namespaces the sandbox needs. Allow the worker’s once, as an administrator:',
      command: fix,
      retry: true,
    })
    expect(checkProblem({ sandbox: fails('NoUserNamespaces'), agents: [] }, 'box')).not.toHaveProperty('command')
    expect(checkProblem({ sandbox: fails('NoUserNamespaces'), agents: [] }, 'box')?.body).toContain('keeps user namespaces off')
    expect(checkProblem({ sandbox: fails('NoUserNamespaces', fix), agents: [], allowed: 'NeedsAdministrator' }, 'box')?.body).toContain(
      'can’t use sudo without a password',
    )
    expect(checkProblem({ sandbox: fails('NoUserNamespaces', fix), agents: [], allowed: 'SandboxStillFails' }, 'box')?.body).toContain(
      'still can’t after that',
    )
    for (const problem of ['NoBubblewrap', 'NoSocat'])
      expect(checkProblem({ sandbox: fails(problem), agents: [] }, 'box')?.title).toBe(
        'The worker on box is missing what its sandbox needs.',
      )
    expect(checkProblem({ sandbox: fails('Failed'), agents: [] }, 'box')?.body).toBe('Althar’s log says what it found.')
  })

  it('says which agent couldn’t start, in its own words where it gave some', () => {
    expect(checkProblem({ sandbox: starts, agents: [{ ...codex, started: false, message: 'Not signed in.' }] }, 'box')).toEqual({
      title: 'Codex couldn’t start on box.',
      body: 'Not signed in.',
      retry: true,
    })
    expect(checkProblem({ sandbox: starts, agents: [{ ...codex, started: false }] }, 'box')).not.toHaveProperty('body')
  })
})

describe('a worker, as the window lists it', () => {
  const capacity = { platform: 'linux', architecture: 'arm64', cpuCores: 1, freeMemoryMib: 2048, freeDiskMib: 640 } as const
  const worker: WorkspaceWorker = {
    workerId: `wrk_${'1'.repeat(32)}`,
    connected: true,
    busy: false,
    providers: ['codex'],
    projects: [],
    task: null,
  }
  const task = { taskId: 'tsk_1', threadId: 'thr_1', title: 'Fix it', project: 'Kestrel' }

  it('says where each stands, and what it has free', () => {
    expect(workerStateOf({ ...worker, connected: false })).toBe('offline')
    expect(workerStateOf({ ...worker, busy: true })).toBe('working')
    expect(workerStateOf({ ...worker, capacity: { ...capacity, freeDiskMib: 0 } })).toBe('full')
    expect(workerStateOf({ ...worker, capacity: { ...capacity, freeMemoryMib: 0 } })).toBe('full')
    expect(workerStateOf({ ...worker, capacity })).toBe('free')
    expect(mibOf(2048)).toBe('2 GB')
    expect(mibOf(640)).toBe('640 MB')
    expect(workerKindOf(capacity)).toBe('Linux · arm64 · 1 core')
    expect(workerKindOf({ ...capacity, cpuCores: 8 })).toBe('Linux · arm64 · 8 cores')
  })

  it('lists it for the load popover on one line: its agents of its number, its CPU and memory, and offline since when', () => {
    // Never as one task: an older release takes one, and a stopped task isn't at work there.
    expect(loadWorkerOf(worker)).toEqual({ id: worker.workerId, name: workerName(worker), state: 'free' })
    const legacy = { ...worker, busy: true, tasks: [task], task }
    expect(loadWorkerOf({ ...legacy, activity: 'idle' })).toEqual({ id: worker.workerId, name: workerName(worker), state: 'free' })
    expect(loadWorkerOf({ ...legacy, activity: 'working' }).state).toBe('working')
    expect(loadWorkerOf(legacy).state).toBe('working')
    const atOnce = { count: 3, own: null, machine: { count: 3, cores: 8, memory: 16 } }
    const two = { ...worker, capacity, atOnce, tasks: [task, { ...task, taskId: 't2', title: 'Fix that' }], task }
    expect(loadWorkerOf(two)).toMatchObject({ state: 'working', agents: { running: 2, atOnce: 3 } })
    expect(loadWorkerOf(two)).not.toHaveProperty('cpu')
    expect(loadWorkerOf(two)).not.toHaveProperty('memory')
    // Its use, where it reports it: memory from what it has free of all it has.
    const used = { ...two, capacity: { ...capacity, totalMemoryMib: 8192, cpuPercent: 46 } }
    expect(loadWorkerOf(used)).toMatchObject({ cpu: 0.46, memory: 0.75 })
    expect(loadWorkerOf({ ...used, tasks: [], task: null })).toMatchObject({ state: 'free', agents: { running: 0, atOnce: 3 } })
    const updating = { ...worker, activity: 'updating', busy: true, atOnce, tasks: [], task: null } as const
    expect(loadWorkerOf(updating)).toMatchObject({ state: 'updating' })
    expect(loadWorkerOf({ ...updating, connected: false }).state).toBe('offline')
    expect(loadWorkerOf(updating)).not.toHaveProperty('agents')
    expect(loadWorkerOf({ ...worker, capacity: { ...capacity, freeDiskMib: 0 } }).state).toBe('full')
    // An update asked for or waiting on its tasks: it says so, idle or at work, and keeps its count.
    const pending = { ...worker, atOnce, update: { state: 'waiting' } } as const
    expect(loadWorkerOf({ ...pending, activity: 'idle', busy: true })).toMatchObject({
      state: 'free',
      updateNext: true,
      agents: { running: 0, atOnce: 3 },
    })
    expect(loadWorkerOf({ ...pending, activity: 'working', tasks: [task], task })).toMatchObject({
      state: 'working',
      updateNext: true,
      agents: { running: 1, atOnce: 3 },
    })
    expect(loadWorkerOf({ ...pending, update: { state: 'asked' }, activity: 'idle' })).toMatchObject({ updateNext: true })
    expect(loadWorkerOf({ ...worker, atOnce, activity: 'idle' })).not.toHaveProperty('updateNext')
    expect(loadWorkerOf({ ...pending, connected: false })).not.toHaveProperty('updateNext')
    // Full or not ready, it still says an update waits; an older release at work, with no number, too.
    expect(loadWorkerOf({ ...pending, capacity: { ...capacity, freeDiskMib: 0 } })).toMatchObject({ state: 'full', updateNext: true })
    const older = { ...worker, update: { state: 'waiting' }, activity: 'working', busy: true, tasks: [task], task } as const
    expect(loadWorkerOf(older)).toMatchObject({ state: 'working', updateNext: true })
    expect(loadWorkerOf(older)).not.toHaveProperty('agents')
    expect(loadWorkerOf({ ...pending, update: { state: 'started' } })).not.toHaveProperty('updateNext')
    // Offline: since when it left, where the workspace says.
    const now = new Date('2026-12-01T12:00:00Z')
    const left = { ...worker, connected: false, seen: { connectedAt: '2026-12-01T09:00:00Z', leftAt: '2026-12-01T11:48:00Z' } }
    expect(loadWorkerOf(left, undefined, now)).toMatchObject({ state: 'offline', away: '12m ago' })
    expect(loadWorkerOf({ ...worker, connected: false }, undefined, now)).not.toHaveProperty('away')
  })

  describe('one that can’t take a task yet', () => {
    const readiness = { sandbox: { starts: true as const }, tools: [], models: [] }
    const said = (agents: ReadonlyArray<{ providerId: string; starts: boolean; problem?: string }>): WorkspaceWorker['readiness'] => ({
      ...readiness,
      agents,
    })
    const added: WorkspaceWorker = { ...worker, capacity, anyProject: true, providers: ['claude-code', 'codex'], signedIn: ['claude-code'] }
    const names = (id: string) => (id === 'claude-code' ? 'Claude Code' : 'Codex')

    it('is not ready where none of the agents signed in there could start, with why, and free where any did', () => {
      const failing = {
        ...added,
        readiness: said([{ providerId: 'claude-code', starts: false, problem: 'Invalid API key · Please run /login' }]),
      }
      expect(workerStateOf(failing)).toBe('unready')
      expect(failedStartsOf(failing)).toEqual([{ providerId: 'claude-code', problem: 'Invalid API key · Please run /login' }])
      expect(loadWorkerOf(failing, names)).toMatchObject({ state: 'unready', why: 'Claude Code couldn’t start' })
      // Idle, though a stopped task's folder is kept there: still not ready, and why.
      const kept = { ...failing, activity: 'idle', busy: true, tasks: [task], task } as const
      expect(loadWorkerOf(kept, names)).toMatchObject({ state: 'unready', why: 'Claude Code couldn’t start' })
      expect(loadWorkerOf({ ...failing, update: { state: 'asked' } }, names)).toMatchObject({ state: 'unready', updateNext: true })
      // Each named, where several are signed in and none started.
      const both = {
        ...added,
        signedIn: ['claude-code', 'codex'],
        readiness: said([
          { providerId: 'claude-code', starts: false },
          { providerId: 'codex', starts: false, problem: 'Not logged in.' },
        ]),
      }
      expect(loadWorkerOf(both, names).why).toBe('Claude Code and Codex couldn’t start')
      // One that starts is enough: a task there runs on it.
      const one = {
        ...both,
        readiness: said([
          { providerId: 'claude-code', starts: false },
          { providerId: 'codex', starts: true },
        ]),
      }
      expect(workerStateOf(one)).toBe('free')
      expect(loadWorkerOf(one, names)).toMatchObject({ state: 'free' })
      expect(loadWorkerOf(one, names)).not.toHaveProperty('why')
      // Its check hasn't said of one signed in yet, none is signed in, or at work, full or offline: as those say.
      expect(workerStateOf({ ...both, readiness: said([{ providerId: 'claude-code', starts: false }]) })).toBe('free')
      expect(workerStateOf({ ...failing, signedIn: [] })).toBe('free')
      expect(workerStateOf({ ...failing, readiness: readiness })).toBe('free')
      expect(workerStateOf({ ...failing, busy: true })).toBe('working')
      expect(workerStateOf({ ...failing, connected: false })).toBe('offline')
      // One its workspace didn't set up says nothing of sign-ins: each agent its check started counts.
      const { signedIn: _none, ...enrolled } = failing
      expect(workerStateOf(enrolled)).toBe('unready')
    })

    it('is not ready where its sandbox can’t start, as its sheet says', () => {
      const blocked = { ...added, readiness: { ...readiness, sandbox: { starts: false as const, problem: 'NoUserNamespaces' } } }
      expect(workerStateOf(blocked)).toBe('unready')
      expect(loadWorkerOf(blocked, names).why).toBe('Its agents’ sandbox can’t start')
      expect(computerWorkerOf(blocked, names).state).toBe('unready')
    })

    it('shows each agent that couldn’t start with why, in its own words', () => {
      const shown = computerWorkerOf(
        { ...added, readiness: said([{ providerId: 'claude-code', starts: false, problem: 'Invalid API key · Please run /login' }]) },
        names,
        true,
      )
      expect(shown.state).toBe('unready')
      expect(shown.agents).toEqual([
        expect.objectContaining({ id: 'claude-code', signedIn: true, started: false, problem: 'Invalid API key · Please run /login' }),
        expect.objectContaining({ id: 'codex', signedIn: false }),
      ])
      const started = computerWorkerOf({ ...added, readiness: said([{ providerId: 'claude-code', starts: true }]) }, names)
      expect(started.agents[0]).toMatchObject({ started: true })
      expect(started.agents[0]).not.toHaveProperty('problem')
    })
  })

  it('lists it for Settings › Computers, with who is signed in where it says, and whether its agents sign in from here', () => {
    const plain = computerWorkerOf(worker, (id) => id.toUpperCase())
    expect(plain).toMatchObject({
      kind: null,
      memoryFree: null,
      diskFree: null,
      tasks: [],
      managed: false,
      reachable: false,
      stranded: false,
    })
    expect(plain.agents).toEqual([expect.objectContaining({ id: 'codex', name: 'CODEX' })])
    expect(plain.agents[0]).not.toHaveProperty('signedIn')
    const added = computerWorkerOf(
      { ...worker, name: 'box', ssh: 'build@box', anyProject: true, signedIn: ['codex'], capacity, connected: false, busy: true, task },
      (id) => id,
      true,
    )
    expect(added).toMatchObject({
      name: 'box',
      kind: 'Linux · arm64 · 1 core',
      memoryFree: '2 GB',
      diskFree: '640 MB',
      tasks: [{ id: 'thr_1', title: 'Fix it', project: 'Kestrel' }],
      managed: true,
      reachable: true,
      stranded: true,
    })
    expect(added.agents[0]?.signedIn).toBe(true)
    expect(computerWorkerOf({ ...worker, signedIn: [] }, (id) => id, true)).toMatchObject({ reachable: false })
  })

  it('names workspace agents the worker cannot run and the provider sign-ins it needs', () => {
    const workspaceAgents = [
      { id: 'copilot-direct', installed: true, accounts: [] },
      {
        id: 'opencode',
        installed: true,
        accounts: [
          {
            id: 'a',
            name: 'Default',
            home: null,
            signIn: 'signed_in' as const,
            paidBy: 'plan' as const,
            outUntil: null,
            adoptedFrom: null,
            providers: [{ id: 'opencode-go', name: 'OpenCode Go', refusedAt: null }],
          },
        ],
      },
    ]
    const shown = computerWorkerOf(
      { ...worker, connected: true, anyProject: true, providers: ['opencode'], signedIn: [] },
      (id) => id,
      false,
      workspaceAgents,
    )
    expect(shown.agents).toEqual([
      expect.objectContaining({ id: 'opencode', signedIn: false, providerNames: ['OpenCode Go'] }),
      expect.objectContaining({ id: 'copilot-direct', unsupported: true }),
    ])
  })

  it('says why its agents’ sandbox can’t start, with the one command that lets it where its check found one', () => {
    const fails = (problem: string, fix?: string) =>
      computerWorkerOf(
        { ...worker, readiness: { sandbox: { starts: false, problem, ...(fix === undefined ? {} : { fix }) }, tools: [], models: [] } },
        (id) => id,
      ).unready
    expect(computerWorkerOf(worker, (id) => id)).not.toHaveProperty('unready')
    expect(computerWorkerOf({ ...worker, readiness: { sandbox: { starts: true }, tools: [], models: [] } }, (id) => id)).not.toHaveProperty(
      'unready',
    )
    expect(fails('NoUserNamespaces', 'sudo sh -c x')).toEqual({
      title: 'Its agents’ sandbox can’t start.',
      body: 'This Linux lets only programs it names make the namespaces it needs. Have its administrator run this once there:',
      command: 'sudo sh -c x',
    })
    expect(fails('NoUserNamespaces')).toMatchObject({ body: expect.stringContaining('keeps user namespaces off') })
    expect(fails('NoBubblewrap')).toMatchObject({ body: expect.stringContaining('add it again') })
    expect(fails('NoSocat')).toMatchObject({ body: expect.stringContaining('add it again') })
    expect(fails('Failed')).toMatchObject({ body: 'Its check found bubblewrap couldn’t make a sandbox there.' })
  })
})

describe('a code’s way, as the dialog draws it', () => {
  it('gives its line, says it is being made, or why the workspace made none', () => {
    const now = 1_000_000
    const base = 'https://github.com/AltharIDE/althar/releases/download/host-v0.2.0'
    // From the host release that has workers, not the repository's latest, which is the desktop's.
    expect(codeView({ code: 'althar-worker1.e30', expiresAt: now + 600_000 }, null, now, base)).toEqual({
      command: `curl -fsSL ${base}/althar-worker.sh | ALTHAR_RELEASE_BASE=${base} sh -s -- join 'althar-worker1.e30'`,
    })
    // One run out is being made again.
    expect(codeView({ code: 'c', expiresAt: now }, null, now, base)).toEqual({ command: null })
    expect(codeView({ code: 'c', expiresAt: now + 20_000 }, null, now, null)).toEqual({ command: null })
    expect(codeView(null, null, now, base)).toEqual({ command: null })
    expect(codeView(null, 'The workspace is busy.', now, base)).toEqual({ command: null, failed: 'The workspace is busy.' })
  })
})

describe('the last step of adding a worker, its connection', () => {
  const base = {
    target: { target: 'build@hermes-box' },
    name: 'hermes-box',
    phase: 'done' as const,
    at: 6,
    log: [],
    workerId: `wrk_${'7'.repeat(32)}`,
  }
  const words = { workspace: 'This Mac', addresses: ['192.168.1.24:6770', '100.88.12.7:6770'] }
  const unreached = {
    tried: [
      { address: '192.168.1.24:6770', result: 'no-answer' as const },
      { address: '100.88.12.7:6770', result: 'no-route' as const },
    ],
    own: { addresses: ['10.0.4.17'], tailscale: false },
  }

  it('waits for it to connect, then says it is finding out why not', () => {
    expect(connectOf(base, words)).toEqual({ reaching: false })
    expect(connectOf({ ...base, reaching: true }, words)).toEqual({ reaching: true })
    // Not yet checked, or stopped at its check: no last step yet.
    expect(connectOf({ ...base, at: 5 }, words)).toBeUndefined()
  })

  it('fails there where it can’t reach its workspace, with what it found and what to do', () => {
    const connect = connectOf({ ...base, reach: { kind: 'reach', reach: unreached } }, words)
    expect(connect?.failed).toBe('It can’t reach This Mac.')
    expect(connect?.reach).toMatchObject({
      title: 'hermes-box can’t reach This Mac',
      line: 'It’s on another network, 10.0.4.x, without Tailscale.',
    })
    expect(connect?.reach?.ways[0]?.title).toBe('Install Tailscale on hermes-box')
  })

  it('fails where it reaches its workspace yet hasn’t connected by its deadline', () => {
    const reached = {
      ...base,
      reach: { kind: 'reach' as const, reach: { ...unreached, tried: [{ address: '100.88.12.7:6770', result: 'answered' as const }] } },
    }
    expect(connectOf(reached, words, true)).toMatchObject({
      failed: 'It reaches This Mac, but hasn’t connected.',
      reach: { title: 'hermes-box reaches This Mac, but hasn’t connected' },
    })
  })

  it('doesn’t fail where it reaches its workspace: it connects in a moment', () => {
    const connect = connectOf(
      { ...base, reach: { kind: 'reach', reach: { ...unreached, tried: [{ address: '100.88.12.7:6770', result: 'answered' }] } } },
      words,
    )
    expect(connect?.failed).toBeUndefined()
    expect(connect?.reach?.tone).toBe('waiting')
  })

  it('fails saying what it can, where its release can’t say or SSH no longer reaches it', () => {
    expect(connectOf({ ...base, reach: { kind: 'unknown' } }, words)?.failed).toBe('It hasn’t connected to This Mac.')
    expect(connectOf({ ...base, reach: { kind: 'off' } }, words)).toMatchObject({
      failed: 'It doesn’t answer over SSH any more.',
      reach: { title: 'hermes-box doesn’t answer over SSH either' },
    })
  })
})
