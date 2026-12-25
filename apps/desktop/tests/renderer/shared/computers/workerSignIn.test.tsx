import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { codedError, type WorkspaceWorker, type WorkspaceWorkers } from '@althar/contracts'

import type { WorkerAgent, WorkerCheck, WorkerSignInEvent, WorkersHost, WorkerUninstall } from '../../../../src/workspaces/workers'
import { keys } from '../../../../src/renderer/data/reads'
import { type Host, ServicesProvider } from '../../../../src/renderer/data/Services'
import {
  checkedAgents,
  checkedUnready,
  checkedWorker,
  checkText,
  computerWorkerOf,
  unreadyOf,
  removedViewOf,
  useRemoveWorker,
  useWorkerCheck,
  useWorkerProjects,
  useWorkerSignIn,
  useWorkerTasks,
  workerStateOf,
} from '../../../../src/renderer/shared/computers/useWorkers'
import { fakeClient, fakeHost } from '../../../fixtures'
import { servicesFor } from '../../../render'

/*
 * An agent's sign-in on a worker, as Settings › Computers drives it (useWorkers.ts): each step its own sign-in says, the
 * line for one run in a terminal there and its Check, and who is signed in held until a read of the workspace says so too.
 */

const box: WorkspaceWorker = {
  workerId: `wrk_${'7'.repeat(32)}`,
  name: 'box',
  ssh: 'althar@box:2222',
  anyProject: true,
  signedIn: [],
  connected: true,
  busy: false,
  providers: ['claude-code', 'codex', 'opencode'],
  projects: [{ id: 'proj_m', name: 'Kestrel' }],
  task: null,
}

/** A window's bridge to its workers, whose sign-in events the test says, and whose check answers as it is told. */
const bridgeOf = (agents: WorkersHost['agents'] = vi.fn(async () => []), check: WorkersHost['check'] = vi.fn(async () => null)) => {
  let listener: ((event: WorkerSignInEvent) => void) | undefined
  const bridge: WorkersHost = {
    release: vi.fn(async () => ({ kind: 'none' as const, newest: null })),
    setup: vi.fn(async () => null),
    setUp: vi.fn(async () => undefined),
    act: vi.fn(async () => undefined),
    onSetup: vi.fn(() => () => undefined),
    agents,
    check,
    uninstall: vi.fn(async () => ({ kind: 'done' as const, stays: [], rule: false })),
    reach: vi.fn(async () => ({ kind: 'unknown' as const })),
    signIn: vi.fn(async () => undefined),
    signInAct: vi.fn(async () => undefined),
    onSignIn: vi.fn((heard) => {
      listener = heard
      return () => undefined
    }),
  }
  return { bridge, say: (event: WorkerSignInEvent) => act(() => listener?.(event)) }
}

const hosted = <A,>(use: () => A, host: Host, client = fakeClient().client) => {
  const services = servicesFor(client, host)
  const wrapper = ({ children }: { children: ReactNode }) => <ServicesProvider value={services}>{children}</ServicesProvider>
  return { ...renderHook(use, { wrapper }), services, client }
}

describe('an agent’s sign-in on a worker', () => {
  it('says nothing of one refused late, once it was taken back or another is under way', async () => {
    const { bridge } = bridgeOf()
    const refusals: Array<() => void> = []
    vi.mocked(bridge.signIn).mockImplementation(
      () => new Promise<undefined>((_, refuse) => void refusals.push(() => refuse(new Error('ssh: refused')))),
    )
    const { result } = hosted(useWorkerSignIn, fakeHost({ workers: bridge }))
    act(() => result.current.start(box, 'codex'))
    act(() => result.current.cancel())
    await act(async () => refusals.shift()?.())
    expect(result.current.signingIn).toBeNull()
    act(() => result.current.start(box, 'codex'))
    act(() => result.current.start(box, 'claude-code'))
    await act(async () => refusals.shift()?.())
    expect(result.current.signingIn).toMatchObject({ agent: 'claude-code', step: { kind: 'starting' } })
  })

  it('shows each step its sign-in says, and once signed in holds who is until a read of the workspace says the same', () => {
    const { bridge, say } = bridgeOf()
    const { result } = hosted(useWorkerSignIn, fakeHost({ workers: bridge }))
    // Nothing under way: what the bridge says is no one's.
    say({ kind: 'failed', message: 'stray' })
    expect(result.current.signingIn).toBeNull()
    act(() => result.current.start(box, 'claude-code'))
    expect(result.current.signingIn).toEqual({ workerId: box.workerId, agent: 'claude-code', step: { kind: 'starting' } })
    expect(bridge.signIn).toHaveBeenCalledWith('althar@box:2222', 'claude-code', 'browser')
    // Its program downloading first: a share of its whole, none where the whole isn't known, never past all of it.
    say({ kind: 'getting', bytes: 50, totalBytes: 200 })
    expect(result.current.signingIn?.step).toEqual({ kind: 'getting', percent: 25 })
    say({ kind: 'getting', bytes: 50 })
    expect(result.current.signingIn?.step).toEqual({ kind: 'getting', percent: 0 })
    say({ kind: 'getting', bytes: 300, totalBytes: 200 })
    expect(result.current.signingIn?.step).toEqual({ kind: 'getting', percent: 100 })
    say({ kind: 'browser', link: 'https://claude.ai/oauth', paste: true })
    expect(result.current.signingIn?.step).toEqual({ kind: 'browser', link: 'https://claude.ai/oauth', paste: true })
    act(() => result.current.paste('CODE#1'))
    expect(bridge.signInAct).toHaveBeenCalledWith({ paste: 'CODE#1' })
    // Check is a terminal sign-in's: on a page's, it shows no checking.
    act(() => result.current.check())
    expect(result.current.signingIn?.step).toEqual({ kind: 'browser', link: 'https://claude.ai/oauth', paste: true })
    say({ kind: 'refused', message: 'That code didn’t work.' })
    expect(result.current.signingIn?.step).toMatchObject({ kind: 'browser', refused: 'That code didn’t work.' })
    // What changes nothing it shows leaves it as it is.
    say({ kind: 'open', url: 'https://claude.ai/oauth' })
    expect(result.current.signingIn?.step).toMatchObject({ kind: 'browser', refused: 'That code didn’t work.' })
    say({ kind: 'device', code: 'ABCD-1234', page: 'https://auth.openai.com/device', minutes: 15 })
    expect(result.current.signingIn?.step).toEqual({ kind: 'code', code: 'ABCD-1234', page: 'https://auth.openai.com/device' })
    // A refusal is a pasted code's: with no code pasted it changes nothing.
    say({ kind: 'refused', message: 'no' })
    expect(result.current.signingIn?.step).toEqual({ kind: 'code', code: 'ABCD-1234', page: 'https://auth.openai.com/device' })
    say({
      kind: 'agents',
      agents: [
        { id: 'claude-code', name: 'Claude Code', signedIn: true },
        { id: 'codex', name: 'Codex', signedIn: false },
      ],
    })
    expect(result.current.signingIn).toBeNull()
    expect(result.current.held.get(box.workerId)).toEqual(['claude-code'])
    // A read that doesn't say so yet leaves it held, the same map; one that does lets it go.
    const before = result.current.held
    const { signedIn: _, ...unsaid } = box
    act(() => result.current.confirmed([{ ...box, signedIn: [] }, unsaid]))
    expect(result.current.held).toBe(before)
    act(() => result.current.confirmed([{ ...box, signedIn: ['claude-code'] }]))
    expect(result.current.held.size).toBe(0)
  })

  it('says why one fails, at its start or later, and Cancel ends it here and on the worker', async () => {
    const { bridge, say } = bridgeOf()
    const { result } = hosted(useWorkerSignIn, fakeHost({ workers: bridge }))
    vi.mocked(bridge.signIn).mockRejectedValueOnce(new Error('ssh: connect to host box port 2222: Connection refused'))
    act(() => result.current.start(box, 'codex'))
    expect(bridge.signIn).toHaveBeenCalledWith('althar@box:2222', 'codex', 'device')
    await waitFor(() =>
      expect(result.current.signingIn?.step).toEqual({ kind: 'failed', message: 'ssh: connect to host box port 2222: Connection refused' }),
    )
    vi.mocked(bridge.signIn).mockRejectedValueOnce('gone')
    act(() => result.current.start(box, 'codex'))
    await waitFor(() => expect(result.current.signingIn?.step).toEqual({ kind: 'failed', message: 'The sign-in couldn’t start.' }))
    act(() => result.current.start(box, 'claude-code'))
    say({ kind: 'failed', message: 'Claude Code couldn’t be downloaded to box.' })
    expect(result.current.signingIn?.step).toEqual({ kind: 'failed', message: 'Claude Code couldn’t be downloaded to box.' })
    act(() => result.current.cancel())
    expect(result.current.signingIn).toBeNull()
    expect(bridge.signInAct).toHaveBeenCalledWith({ cancel: true })
    // A worker set up with no SSH address has no way to sign in from here.
    const { ssh: _, ...unreachable } = box
    act(() => result.current.start(unreachable, 'codex'))
    expect(result.current.signingIn).toBeNull()
  })

  it('keeps a sign-in run in a terminal, its line and Check, until the worker’s check finds it signed in', async () => {
    let answer: () => Promise<ReadonlyArray<WorkerAgent>> = async () => [{ id: 'opencode', name: 'OpenCode', signedIn: false }]
    const { bridge, say } = bridgeOf(vi.fn(() => answer()))
    const { result } = hosted(useWorkerSignIn, fakeHost({ workers: bridge }))
    // Check before any sign-in asks nothing.
    act(() => result.current.check())
    expect(bridge.agents).not.toHaveBeenCalled()
    act(() => result.current.start(box, 'opencode'))
    const command = "ssh -t -p 2222 althar@box '~/.althar/bin/opencode auth login'"
    say({ kind: 'terminal', command })
    expect(result.current.signingIn?.step).toEqual({ kind: 'terminal', command })
    // Its first check, before it is run there: not signed in, so the line stays.
    say({ kind: 'agents', agents: [{ id: 'opencode', name: 'OpenCode', signedIn: false }] })
    expect(result.current.signingIn?.step).toEqual({ kind: 'terminal', command })
    // Check shows it checking at once; not signed in yet, it says so.
    act(() => result.current.check())
    expect(result.current.signingIn?.step).toEqual({ kind: 'terminal', command, checking: true, notYet: false })
    expect(bridge.agents).toHaveBeenCalledWith('althar@box:2222')
    await waitFor(() => expect(result.current.signingIn?.step).toEqual({ kind: 'terminal', command, checking: false, notYet: true }))
    // A check that couldn't reach it says nothing either way.
    answer = async () => Promise.reject(new Error('ssh: timed out'))
    act(() => result.current.check())
    await waitFor(() => expect(result.current.signingIn?.step).toEqual({ kind: 'terminal', command, checking: false, notYet: false }))
    // Signed in there: the line goes, and who is signed in is held.
    answer = async () => [
      { id: 'opencode', name: 'OpenCode', signedIn: true },
      { id: 'codex', name: 'Codex', signedIn: true },
    ]
    act(() => result.current.check())
    await waitFor(() => expect(result.current.signingIn).toBeNull())
    expect(result.current.held.get(box.workerId)).toEqual(['opencode', 'codex'])
  })

  it('lets a check’s late answer change nothing once that sign-in is over, or another is under way', async () => {
    let answered: (agents: ReadonlyArray<WorkerAgent>) => void = () => undefined
    const { bridge, say } = bridgeOf(vi.fn(() => new Promise<ReadonlyArray<WorkerAgent>>((done) => (answered = done))))
    const { result } = hosted(useWorkerSignIn, fakeHost({ workers: bridge }))
    const command = "ssh -t althar@box '~/.althar/bin/opencode auth login'"
    act(() => result.current.start(box, 'opencode'))
    say({ kind: 'terminal', command })
    act(() => result.current.check())
    act(() => result.current.cancel())
    await act(async () => answered([{ id: 'opencode', name: 'OpenCode', signedIn: false }]))
    expect(result.current.signingIn).toBeNull()
    // Asked for OpenCode, answered once Claude Code's sign-in is under way instead: Claude Code's stays as it is.
    act(() => result.current.start(box, 'opencode'))
    say({ kind: 'terminal', command })
    act(() => result.current.check())
    act(() => result.current.start(box, 'claude-code'))
    await act(async () => answered([{ id: 'opencode', name: 'OpenCode', signedIn: false }]))
    expect(result.current.signingIn).toEqual({ workerId: box.workerId, agent: 'claude-code', step: { kind: 'starting' } })
  })

  it('does nothing in a window with no way to reach workers', () => {
    const { result } = hosted(useWorkerSignIn, fakeHost({ workers: undefined }))
    act(() => result.current.start(box, 'codex'))
    act(() => result.current.paste('CODE'))
    act(() => result.current.check())
    act(() => result.current.cancel())
    expect(result.current.signingIn).toBeNull()
  })
})

describe('a worker taken out, or its projects changed', () => {
  const read: WorkspaceWorkers = { enabled: true, workers: [box, { ...box, workerId: `wrk_${'8'.repeat(32)}`, name: 'other' }] }

  it('is off the list at once, kept off over every read until one no longer lists it, and back with why where it refuses', async () => {
    const { client } = fakeClient()
    const { result } = hosted(() => useRemoveWorker(), fakeHost(), client)
    // Its tasks coming back take a while: the workspace answers once they are.
    let answered: () => void = () => undefined
    vi.mocked(client.removeWorker).mockImplementationOnce(() => new Promise<void>((done) => (answered = () => done())))
    act(() => result.current.remove(box, false))
    expect([...result.current.hidden]).toEqual([box.workerId])
    expect(client.removeWorker).toHaveBeenCalledWith({ workerId: box.workerId })
    // A read landing meanwhile still lists it: it stays off.
    act(() => result.current.confirmed(read.workers))
    expect([...result.current.hidden]).toEqual([box.workerId])
    await act(async () => answered())
    // Removed, and a read from before it went still lists it: still off, until a read doesn't.
    act(() => result.current.confirmed(read.workers))
    expect([...result.current.hidden]).toEqual([box.workerId])
    act(() => result.current.confirmed(read.workers.filter((one) => one.workerId !== box.workerId)))
    expect(result.current.hidden.size).toBe(0)
    // Refused as its leads are at work there: back on the list, with the workspace's words, and its Remove now offers to stop them.
    vi.mocked(client.removeWorker).mockRejectedValueOnce(codedError({ _tag: 'WorkerRemoveRefused', why: 'working', name: 'box', count: 2 }))
    act(() => result.current.remove(box, false))
    await waitFor(() => expect(result.current.failed).toBe('box is at work on 2 tasks. Stop its work to remove it.'))
    expect(result.current.hidden.size).toBe(0)
    expect(result.current.working).toBe(box.workerId)
    expect(result.current.removed).toEqual([])
    vi.mocked(client.removeWorker).mockRejectedValueOnce('gone')
    act(() => result.current.remove(box, true))
    expect(client.removeWorker).toHaveBeenLastCalledWith({ workerId: box.workerId, stopWork: true })
    await waitFor(() => expect(result.current.failed).toBe("Althar's runtime didn't answer. If it keeps happening, restart Althar."))
    expect(result.current.working).toBeNull()
    expect(result.current.hidden.size).toBe(0)
    // Shown offline, its dialog said its tasks move as its last turn there left them: the removal says the person was told.
    vi.mocked(client.removeWorker).mockResolvedValueOnce(undefined)
    act(() => result.current.remove({ ...box, connected: false }, false))
    expect(client.removeWorker).toHaveBeenLastCalledWith({ workerId: box.workerId, fromLastTurn: true })
  })

  it('says what came of a removed worker taking itself off its computer, asked over SSH, or that it does so later', async () => {
    const { client } = fakeClient()
    let answer: (found: WorkerUninstall) => void = () => undefined
    const uninstall = vi.fn(
      () =>
        new Promise<WorkerUninstall>((resolve) => {
          answer = resolve
        }),
    )
    const { result } = hosted(() => useRemoveWorker({ uninstall }), fakeHost(), client)
    act(() => result.current.remove(box, false))
    // At once: being found out, over the SSH address it was set up at, for that worker, once the home has removed it.
    expect(result.current.removed.map(removedViewOf)).toEqual([{ id: box.workerId, name: 'box', state: 'asking' }])
    await waitFor(() => expect(uninstall).toHaveBeenCalledWith('althar@box:2222', box.workerId))
    act(() => answer({ kind: 'done', stays: [], rule: true }))
    await waitFor(() =>
      expect(result.current.removed.map(removedViewOf)).toEqual([{ id: box.workerId, name: 'box', state: 'gone', rule: true }]),
    )
    act(() => result.current.dismiss(box.workerId))
    // Offline, its home knows only the SSH address it set it up at, not what it runs: it is asked all the same.
    act(() => result.current.remove({ ...box, connected: false, anyProject: undefined } as WorkspaceWorker, false))
    expect(result.current.removed.map(removedViewOf)).toEqual([{ id: box.workerId, name: 'box', state: 'asking' }])
    await waitFor(() => expect(uninstall).toHaveBeenCalledTimes(2))
    act(() => answer({ kind: 'elsewhere' }))
    await waitFor(() => expect(result.current.removed.map(removedViewOf)).toEqual([{ id: box.workerId, name: 'box', state: 'elsewhere' }]))
    act(() => result.current.dismiss(box.workerId))
    expect(result.current.removed).toEqual([])
    // One with no SSH address does so once it next reaches its home; one enrolled by command has nothing to take off.
    act(() => result.current.remove({ ...box, ssh: undefined } as WorkspaceWorker, false))
    expect(result.current.removed.map(removedViewOf)).toEqual([{ id: box.workerId, name: 'box', state: 'later' }])
    act(() => result.current.dismiss(box.workerId))
    act(() => result.current.remove({ ...box, ssh: undefined, anyProject: undefined } as WorkspaceWorker, false))
    expect(result.current.removed).toEqual([])
    expect(uninstall).toHaveBeenCalledTimes(2)
  })

  it('reads the tasks its Remove names afresh, and says a refresh that failed over what an earlier read found', async () => {
    const { client } = fakeClient()
    const task = { taskId: 't1', threadId: 'thr_1', title: 'Fix the login redirect', project: 'Kestrel', on: 'placed' as const }
    vi.mocked(client.getWorkerTasks).mockResolvedValueOnce({ tasks: [] })
    const { result } = hosted(() => useWorkerTasks(box.workerId), fakeHost(), client)
    expect(result.current.tasks).toEqual({ state: 'reading' })
    await waitFor(() => expect(result.current.tasks).toEqual({ state: 'read', tasks: [] }))
    // Read again, and refused: not the empty list from before, which may hide a task put on it since.
    vi.mocked(client.getWorkerTasks).mockRejectedValueOnce(new Error('The runtime is busy.'))
    act(() => result.current.retry())
    await waitFor(() => expect(result.current.tasks).toEqual({ state: 'failed' }))
    vi.mocked(client.getWorkerTasks).mockResolvedValueOnce({ tasks: [task] })
    act(() => result.current.retry())
    await waitFor(() => expect(result.current.tasks).toEqual({ state: 'read', tasks: [task] }))
  })

  it('shows its projects at once, on it alone, and takes them back with why where the workspace refuses', async () => {
    const { client } = fakeClient()
    const { result, services } = hosted(useWorkerProjects, fakeHost(), client)
    services.cache.setQueryData(keys.workers, read)
    vi.mocked(client.setWorkerProjects).mockRejectedValueOnce(new Error('No such project.'))
    act(() => result.current.set(box.workerId, []))
    const now = services.cache.getQueryData<WorkspaceWorkers>(keys.workers)?.workers
    expect(now?.map(({ projects }) => projects.length)).toEqual([0, 1])
    expect(client.setWorkerProjects).toHaveBeenCalledWith({ workerId: box.workerId, projectIds: [] })
    await waitFor(() => expect(result.current.failed).toBe('No such project.'))
    vi.mocked(client.setWorkerProjects).mockRejectedValueOnce('gone')
    act(() => result.current.set(box.workerId, [{ id: 'proj_m', name: 'Kestrel' }]))
    await waitFor(() => expect(result.current.failed).toBe('Couldn’t change its projects.'))
    services.cache.removeQueries({ queryKey: keys.workers })
    act(() => result.current.set(box.workerId, []))
    expect(services.cache.getQueryData(keys.workers)).toBeUndefined()
  })
})

describe('Check again on a worker’s sandbox problem', () => {
  const fix = "sudo sh -c 'apparmor_parser -r /etc/apparmor.d/althar-worker-bwrap'"
  const blocked: WorkspaceWorker = {
    ...box,
    readiness: { sandbox: { starts: false, problem: 'NoUserNamespaces', fix }, tools: [], models: [] },
  }
  const starts: WorkspaceWorker = { ...blocked, readiness: { sandbox: { starts: true }, tools: [], models: [] } }

  it('clears the problem as soon as the check says the sandbox starts, and lets go once the workspace says so too', async () => {
    let answer: (sandbox: WorkerCheck['sandbox'] | null) => void = () => undefined
    const check = vi.fn(() => new Promise<WorkerCheck['sandbox'] | null>((resolve) => (answer = resolve)))
    const { bridge } = bridgeOf(undefined, check)
    const { result } = hosted(useWorkerCheck, fakeHost({ workers: bridge }))
    act(() => result.current.check(blocked))
    expect(check).toHaveBeenCalledWith('althar@box:2222')
    // At once: the press says it checks, over the problem as the workspace still has it.
    const view = () => result.current.checks.get(box.workerId)
    expect(view()).toEqual({ kind: 'checking' })
    const under = checkedUnready(unreadyOf(checkedWorker(blocked, view())), view(), 'box')
    expect(under).toMatchObject({ title: 'Its agents’ sandbox can’t start.', command: fix, checking: true })
    // A read of the workspace that still says it fails changes nothing while it checks.
    act(() => result.current.confirmed([blocked]))
    expect(view()).toEqual({ kind: 'checking' })
    await act(async () => answer({ starts: true }))
    expect(view()).toEqual({ kind: 'checked', sandbox: { starts: true } })
    // Its problem is gone at once, though the workspace hasn't heard yet.
    expect(unreadyOf(checkedWorker(blocked, view()))).toBeUndefined()
    act(() => result.current.confirmed([blocked]))
    expect(view()).toBeDefined()
    act(() => result.current.confirmed([starts]))
    expect(view()).toBeUndefined()
  })

  it('says it still fails with the check’s own command, and why where it couldn’t check', async () => {
    const answers: Array<() => Promise<WorkerCheck['sandbox'] | null>> = [
      async () => ({ starts: false, problem: 'NoUserNamespaces', fix: 'sudo sh -c new' }),
      async () => {
        throw new Error('Unreachable')
      },
      async () => null,
    ]
    const check = vi.fn(() => (answers.shift() ?? (async () => null))())
    const { bridge } = bridgeOf(undefined, check)
    const { result } = hosted(useWorkerCheck, fakeHost({ workers: bridge }))
    const view = () => result.current.checks.get(box.workerId)
    act(() => result.current.check(blocked))
    await waitFor(() => expect(view()?.kind).toBe('checked'))
    expect(checkedUnready(unreadyOf(checkedWorker(blocked, view())), view(), 'box')).toMatchObject({
      command: 'sudo sh -c new',
      note: checkText.stillFails,
    })
    // The workspace agreeing it fails keeps the line; the press again checks again.
    act(() => result.current.confirmed([blocked]))
    expect(view()?.kind).toBe('checked')
    act(() => result.current.check(blocked))
    await waitFor(() => expect(view()).toEqual({ kind: 'failed' }))
    expect(checkedUnready(unreadyOf(blocked), view(), 'box')?.note).toBe('Couldn’t check box over SSH. Althar’s log says why.')
    // A release that doesn't say its check: the workspace's reads stand, with why nothing changed.
    act(() => result.current.check(blocked))
    await waitFor(() => expect(view()).toEqual({ kind: 'unsaid' }))
    const unsaid = checkedUnready(unreadyOf(checkedWorker(blocked, view())), view(), 'box')
    expect(unsaid).toMatchObject({ command: fix, note: 'box’s release doesn’t say what its check found. Update it, then check again.' })
    // A worker without an SSH address isn't checked from here.
    act(() => result.current.check({ ...blocked, ssh: undefined }))
    expect(check).toHaveBeenCalledTimes(3)
    expect(view()).toEqual({ kind: 'unsaid' })
  })
})

describe('Check again on an agent signed in on a worker that couldn’t start', () => {
  const said = (agents: NonNullable<NonNullable<WorkspaceWorker['readiness']>['agents']>): WorkspaceWorker => ({
    ...box,
    signedIn: ['claude-code'],
    readiness: { sandbox: { starts: true }, tools: [], models: [], agents },
  })
  const failing = said([{ providerId: 'claude-code', starts: false, problem: 'Invalid API key · Please run /login' }])
  const starts = said([{ providerId: 'claude-code', starts: true }])
  const claude = { id: 'claude-code', name: 'Claude Code', signedIn: true }
  /** Its row as Settings › Computers shows it, with the press as it stands. */
  const rowOf = (worker: WorkspaceWorker, view: Parameters<typeof checkedAgents>[1]) =>
    checkedAgents(computerWorkerOf(checkedWorker(worker, view), (id) => id, true).agents, view, 'box').find(
      (agent) => agent.id === 'claude-code',
    )

  it('runs the worker’s whole check, says so at once, and takes it as started until the workspace says so too', async () => {
    let answer: (agents: WorkerCheck['agents']) => void = () => undefined
    const agents = vi.fn(() => new Promise<WorkerCheck['agents']>((resolve) => (answer = resolve)))
    const check = vi.fn(async () => null)
    const { bridge } = bridgeOf(agents, check)
    const { result } = hosted(useWorkerCheck, fakeHost({ workers: bridge }))
    const view = () => result.current.checks.get(box.workerId)
    act(() => result.current.check(failing))
    // Its sandbox starts, so it is the agents that are checked: each signed in, started once.
    expect(agents).toHaveBeenCalledWith('althar@box:2222')
    expect(check).not.toHaveBeenCalled()
    expect(rowOf(failing, view())).toMatchObject({ started: false, problem: 'Invalid API key · Please run /login', checking: true })
    act(() => result.current.confirmed([failing]))
    expect(view()).toEqual({ kind: 'checking' })
    await act(async () => answer([{ ...claude, started: true }]))
    // It starts now: the worker takes a task at once, though the workspace hasn't heard yet.
    expect(rowOf(failing, view())).toMatchObject({ started: true })
    expect(rowOf(failing, view())).not.toHaveProperty('note')
    expect(workerStateOf(checkedWorker(failing, view()))).toBe('free')
    act(() => result.current.confirmed([failing]))
    expect(view()).toBeDefined()
    act(() => result.current.confirmed([starts]))
    expect(view()).toBeUndefined()
  })

  it('says it still can’t start, with why as the check found it; signed out, where it found that; and why it couldn’t check', async () => {
    const answers: Array<() => Promise<WorkerCheck['agents']>> = [
      async () => [{ ...claude, started: false, message: 'OAuth token has expired.' }],
      async () => [{ ...claude, signedIn: false }],
      async () => {
        throw new Error('Unreachable')
      },
      async () => [],
    ]
    const agents = vi.fn(() => (answers.shift() ?? (async () => []))())
    const { bridge } = bridgeOf(agents)
    const { result } = hosted(useWorkerCheck, fakeHost({ workers: bridge }))
    const view = () => result.current.checks.get(box.workerId)
    act(() => result.current.check(failing))
    await waitFor(() => expect(view()?.kind).toBe('agents'))
    expect(rowOf(failing, view())).toMatchObject({ problem: 'OAuth token has expired.', note: checkText.stillFails })
    expect(workerStateOf(checkedWorker(failing, view()))).toBe('unready')
    // The workspace agreeing it fails keeps the line, until the next press.
    act(() => result.current.confirmed([failing]))
    expect(view()?.kind).toBe('agents')
    // Signed out there: its row offers its sign-in, held until the workspace says so too.
    act(() => result.current.check(failing))
    await waitFor(() => expect(view()).toMatchObject({ kind: 'agents', agents: [{ signedIn: false }] }))
    expect(rowOf(failing, view())).toMatchObject({ signedIn: false })
    expect(rowOf(failing, view())).not.toHaveProperty('note')
    act(() => result.current.confirmed([failing]))
    expect(view()?.kind).toBe('agents')
    act(() => result.current.confirmed([{ ...failing, signedIn: [] }]))
    expect(view()).toBeUndefined()
    act(() => result.current.check(failing))
    await waitFor(() => expect(view()).toEqual({ kind: 'failed' }))
    expect(rowOf(failing, view())?.note).toBe('Couldn’t check box over SSH. Althar’s log says why.')
    // A release that doesn't say its check: the workspace's reads stand, with why nothing changed.
    act(() => result.current.check(failing))
    await waitFor(() => expect(view()).toEqual({ kind: 'unsaid' }))
    expect(rowOf(failing, view())).toMatchObject({
      started: false,
      note: 'box’s release doesn’t say what its check found. Update it, then check again.',
    })
    // Its note goes once the workspace says it starts after all.
    act(() => result.current.confirmed([starts]))
    expect(view()).toBeUndefined()
  })
})
