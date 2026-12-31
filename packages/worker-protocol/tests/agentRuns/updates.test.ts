import { status } from '@grpc/grpc-js'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  WORKER_UPDATE_LOST,
  WORKER_UPDATE_UNSUPPORTED,
  withWorkerLeavingGrace,
  withWorkerUpdateTiming,
} from '../../src/agentRuns/agentRuns.ts'
import { AgentRunOutcome, AgentWorkerUpdateOutcome } from '../../src/index.ts'
import { connect, current, ended, home, kinds, last, projectId, said as heard, send, workerId, folderId } from './worker.ts'

/*
 * A worker its home brings to its own release as it connects on another, or the person asks to update from its home: told at once where it is connected and between runs, else on its
 * next stream; it says it started, has nothing newer, waits for its own work or failed, and comes back on its new
 * release. Where it stands is said for a while after, then forgotten.
 */

const updatable = { release: '1.0.0', updatesOnRequest: true }
const said = (call: ReturnType<typeof connect>, outcome: AgentWorkerUpdateOutcome, value: { version?: string; message?: string } = {}) =>
  send(call, { case: 'updateState', value: { outcome, ...value } })

afterEach(() => void vi.useRealTimers())

describe('an update', () => {
  it('finishes an update on a replacement stream before taking the idle folder back up', async () => {
    const { pool } = home()
    const worker = { ...current, ...updatable, capabilities: [{ projectId, providerId: 'codex', folderRuns: true, helperAgents: true }] }
    const first = connect(pool, worker)
    const opening = pool.start(workerId, { projectId, providerId: '', folderId }, { keep: true })
    const { runId } = (await heard(first, 'start')).value
    const workspacePath = '/kept'
    send(first, { case: 'ready', value: { runId, workspacePath } })
    const folder = await opening
    pool.update(workerId)
    folder.release!()
    expect(folder.away!()).toBe(true)
    const kept = { ...worker, detachedRuns: [runId] }
    const updating = connect(pool, kept)
    expect(kinds(updating)).toEqual(['hello', 'update'])
    said(updating, AgentWorkerUpdateOutcome.STARTED)
    const replacement = connect(pool, kept)
    expect(kinds(replacement)).toEqual(['hello'])
    updating.emit('close')
    await heard(replacement, 'update')
    expect(kinds(replacement)).not.toContain('resume')
    said(replacement, AgentWorkerUpdateOutcome.CURRENT)
    expect(last(replacement, 'resume').value.runId).toBe(runId)
    send(replacement, { case: 'resumed', value: { runId, workspacePath } })
    await vi.waitFor(() => expect(folder.ownsRun()).toBe(true))
  })

  it('is told to a worker connected and between runs, which comes back on its new release', () => {
    const { pool } = home()
    const call = connect(pool, updatable)
    expect(pool.update(workerId)).toBe(true)
    expect(kinds(call)).toEqual(['hello', 'update'])
    expect(pool.updateOf(workerId)).toEqual({ state: 'started' })
    // It can't be taken back once told, nor is a start placed on the worker meanwhile.
    expect(pool.cancelUpdate(workerId)).toBe(false)
    expect(pool.list(projectId)[0]).toMatchObject({ busy: true })
    said(call, AgentWorkerUpdateOutcome.STARTED)
    call.emit('close')
    connect(pool, { ...updatable, release: '1.1.0' })
    expect(pool.updateOf(workerId)).toEqual({ state: 'done', version: '1.1.0' })
  })

  it('says where the worker has nothing newer, or failed in its words or none', () => {
    const { pool } = home()
    const call = connect(pool, updatable)
    pool.update(workerId)
    said(call, AgentWorkerUpdateOutcome.CURRENT, { version: '1.0.0' })
    expect(pool.updateOf(workerId)).toEqual({ state: 'current', version: '1.0.0' })
    pool.update(workerId)
    said(call, AgentWorkerUpdateOutcome.CURRENT)
    expect(pool.updateOf(workerId)).toEqual({ state: 'current' })
    pool.update(workerId)
    said(call, AgentWorkerUpdateOutcome.FAILED, { message: '  The disk is full.  ' })
    expect(pool.updateOf(workerId)).toEqual({ state: 'failed', message: 'The disk is full.' })
    pool.update(workerId)
    said(call, AgentWorkerUpdateOutcome.FAILED)
    expect(pool.updateOf(workerId)).toEqual({ state: 'failed', message: 'Its updater stopped without saying why.' })
    expect(ended(call)).toEqual([])
  })

  it('is asked again, sooner the first times, where the worker waits for its own work', () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] })
    const restore = withWorkerUpdateTiming({ retryMs: 1_000, retryMaxMs: 1_500 })
    try {
      const { pool } = home()
      const call = connect(pool, updatable)
      pool.update(workerId)
      said(call, AgentWorkerUpdateOutcome.WAITING)
      expect(pool.updateOf(workerId)).toEqual({ state: 'waiting' })
      vi.advanceTimersByTime(1_000)
      expect(kinds(call).filter((kind) => kind === 'update')).toHaveLength(2)
      said(call, AgentWorkerUpdateOutcome.WAITING)
      vi.advanceTimersByTime(1_499)
      expect(kinds(call).filter((kind) => kind === 'update')).toHaveLength(2)
      vi.advanceTimersByTime(1)
      expect(kinds(call).filter((kind) => kind === 'update')).toHaveLength(3)
      said(call, AgentWorkerUpdateOutcome.WAITING)
      // Asked again by the person: now, not at its retry.
      expect(pool.update(workerId)).toBe(true)
      expect(kinds(call).filter((kind) => kind === 'update')).toHaveLength(4)
    } finally {
      restore()
    }
  })

  it('waits for a worker’s run, its next stream, or the workspace’s hold on it, and is taken back until it is told', async () => {
    const { pool } = home()
    // Not connected: asked once it is, on what it last ran.
    expect(pool.update(workerId, '0.9.0')).toBe(true)
    expect(pool.updateOf(workerId)).toEqual({ state: 'asked' })
    expect(pool.cancelUpdate(workerId)).toBe(true)
    expect(pool.cancelUpdate(workerId)).toBe(false)
    expect(pool.updateOf(workerId)).toBeUndefined()
    pool.update(workerId, '1.0.0')
    const first = connect(pool, updatable)
    expect(kinds(first)).toEqual(['hello', 'update'])
    said(first, AgentWorkerUpdateOutcome.CURRENT)
    // Back on another release than it last ran: done.
    first.emit('close')
    pool.update(workerId, '0.9.0')
    connect(pool, updatable)
    expect(pool.updateOf(workerId)).toEqual({ state: 'done', version: '1.0.0' })
    // Held for a task the workspace readies there: told once the hold is lifted.
    const { pool: holder } = home()
    const call = connect(holder, updatable)
    let holding = true
    holder.update(workerId, undefined, () => holding)
    expect(kinds(call)).toEqual(['hello'])
    holding = false
    holder.retryUpdate(workerId)
    expect(kinds(call)).toEqual(['hello', 'update'])
  })

  it('isn’t asked of a connected worker that can’t be, and fails where one connects that can’t', () => {
    const { pool } = home()
    const call = connect(pool, { release: '1.0.0' })
    expect(pool.update(workerId)).toBe(false)
    call.emit('close')
    pool.update(workerId)
    connect(pool, { release: '1.0.0' })
    expect(pool.updateOf(workerId)).toEqual({ state: 'failed', message: WORKER_UPDATE_UNSUPPORTED })
  })

  it('fails where the worker began and never came back, and is forgotten a while after it ended', () => {
    vi.useFakeTimers({ toFake: ['performance'] })
    const restore = withWorkerUpdateTiming({ returnMs: 1_000, shownMs: 1_000, failedShownMs: 2_000 })
    try {
      const { pool } = home()
      const call = connect(pool, updatable)
      pool.update(workerId)
      call.emit('close')
      vi.advanceTimersByTime(1_001)
      expect(pool.updateOf(workerId)).toEqual({ state: 'failed', message: WORKER_UPDATE_LOST })
      vi.advanceTimersByTime(2_001)
      expect(pool.updateOf(workerId)).toBeUndefined()
      const back = connect(pool, updatable)
      pool.update(workerId)
      said(back, AgentWorkerUpdateOutcome.CURRENT)
      vi.advanceTimersByTime(1_001)
      expect(pool.updateOf(workerId)).toBeUndefined()
    } finally {
      restore()
    }
  })

  it('waits for the run a worker is at, and is told on its next stream', async () => {
    const { pool } = home()
    const call = connect(pool, updatable)
    void pool.start(workerId, { projectId, providerId: 'codex', folderId }).catch(() => undefined)
    const { value } = await heard(call, 'start')
    expect(pool.update(workerId)).toBe(true)
    expect(kinds(call)).not.toContain('update')
    // Held by its run, it waits, and says so: never read as being got.
    expect(pool.updateOf(workerId)).toEqual({ state: 'waiting' })
    // The run ends its stream: the worker is told on its next.
    send(call, { case: 'exit', value: { runId: value.runId, outcome: AgentRunOutcome.START_FAILED } })
    expect([kinds(call).includes('update'), call.ended]).toEqual([false, true])
    expect(kinds(connect(pool, updatable))).toEqual(['hello', 'update'])
  })

  it('ends the stream where the worker says how an update went that wasn’t asked, or says it wrongly', () => {
    const { pool } = home()
    const unasked = connect(pool, updatable)
    said(unasked, AgentWorkerUpdateOutcome.CURRENT)
    expect(ended(unasked)).toEqual([
      { code: status.FAILED_PRECONDITION, message: 'The worker said how an update went that wasn’t asked for.' },
    ])
    const other = home()
    const long = connect(other.pool, updatable)
    other.pool.update(workerId)
    said(long, AgentWorkerUpdateOutcome.CURRENT, { version: 'v'.repeat(65) })
    expect(ended(long)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent an invalid update version.' }])
    const third = home()
    const unknown = connect(third.pool, updatable)
    third.pool.update(workerId)
    said(unknown, AgentWorkerUpdateOutcome.UNSPECIFIED)
    expect(ended(unknown)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent an invalid update outcome.' }])
  })
})

describe('the workspace’s own release', () => {
  const naming = { ...updatable, takesNamedRelease: true }
  const updates = (call: ReturnType<typeof connect>) => kinds(call).filter((kind) => kind === 'update').length

  it('is named to a worker that connects on another, which comes back on it; one on it already, or that can’t be asked, hears none', () => {
    const { pool } = home({}, { release: '1.1.0' })
    expect(pool.release).toBe('1.1.0')
    const call = connect(pool, naming)
    expect(kinds(call)).toEqual(['hello', 'update'])
    expect(last(call, 'update').value).toMatchObject({ release: '1.1.0', anyway: false })
    expect(pool.updateOf(workerId)).toEqual({ state: 'started' })
    said(call, AgentWorkerUpdateOutcome.STARTED)
    call.emit('close')
    const back = connect(pool, { ...naming, release: '1.1.0' })
    expect(pool.updateOf(workerId)).toEqual({ state: 'done', version: '1.1.0' })
    expect(updates(back)).toBe(0)
    // Asked again by the person, on its release already: its updater says so.
    expect(pool.update(workerId)).toBe(true)
    expect(last(back, 'update').value.release).toBe('1.1.0')
    const { pool: other } = home({}, { release: '1.1.0' })
    expect(updates(connect(other, { release: '1.0.0' }))).toBe(0)
    expect(other.updateOf(workerId)).toBeUndefined()
    // A workspace that names none, as before this, names nothing as a worker connects.
    const { pool: older } = home()
    expect(updates(connect(older, naming))).toBe(0)
    // Nor does one that names an empty one: its worker's updater would find no release asked and say it's current.
    const { pool: empty } = home({}, { release: '' })
    expect(updates(connect(empty, naming))).toBe(0)
    expect(empty.updateOf(workerId)).toBeUndefined()
  })

  // hermes-box, told as it connected, said it started and then that something of its own still ran: told is only
  // started, and its updater's answer is what it waits on, never a release being got.
  it('told to a busy worker as it connects, waits once its updater says something of its own runs', () => {
    const { pool } = home({}, { release: '1.1.0' })
    const call = connect(pool, naming)
    expect(pool.updateOf(workerId)).toEqual({ state: 'started' })
    said(call, AgentWorkerUpdateOutcome.STARTED)
    expect(pool.updateOf(workerId)).toEqual({ state: 'started' })
    said(call, AgentWorkerUpdateOutcome.WAITING, { version: '1.1.0' })
    expect(pool.updateOf(workerId)).toEqual({ state: 'waiting' })
    expect(ended(call)).toEqual([])
  })

  it('waits while the workspace readies a task there, taking no new task meanwhile, and goes anyway where the person says', () => {
    const { pool } = home({}, { release: '1.1.0' })
    let holding = true
    pool.holdUpdatesWhile(() => holding)
    const call = connect(pool, naming)
    expect(kinds(call)).toEqual(['hello'])
    expect(pool.updateOf(workerId)).toEqual({ state: 'waiting' })
    expect(pool.list(projectId)[0]).toMatchObject({ busy: true })
    // Update anyway: told now, whatever holds it, and said so to the worker, which stops what runs there.
    expect(pool.update(workerId, undefined, undefined, true)).toBe(true)
    expect(last(call, 'update').value).toMatchObject({ release: '1.1.0', anyway: true })
    holding = false
  })

  it('reopens a previous task while another holds the update, but starts nothing new or during the update', async () => {
    const { pool } = home({ ranHere: (worker, folder) => worker === workerId && folder === folderId })
    const worker = { ...naming, sideBySide: true }
    const running = connect(pool, worker)
    const returning = { projectId, providerId: 'codex', folderId }
    void pool.start(workerId, { ...returning, folderId: 'ws_' + '6'.repeat(32) }).catch(() => undefined)
    await heard(running, 'start')
    pool.update(workerId)
    const beside = connect(pool, worker)
    await expect(pool.start(workerId, { ...returning, folderId: 'ws_' + '7'.repeat(32) })).rejects.toThrow(/before its next task/)
    void pool.start(workerId, returning).catch(() => undefined)
    await heard(beside, 'start')
    expect(pool.updateOf(workerId)).toEqual({ state: 'waiting' })
    const idle = connect(pool, worker)
    running.emit('close')
    beside.emit('close')
    await heard(idle, 'update')
    expect(pool.updateOf(workerId)).toEqual({ state: 'started' })
    await expect(pool.start(workerId, returning)).rejects.toThrow(/updating/)
  })

  it('goes anyway beside a run, on the stream that waits for work, never on the run’s own', async () => {
    const { pool } = home()
    const running = connect(pool, { ...naming, sideBySide: true })
    void pool.start(workerId, { projectId, providerId: 'codex', folderId }).catch(() => undefined)
    await heard(running, 'start')
    pool.update(workerId)
    expect(updates(running)).toBe(0)
    expect(pool.updateOf(workerId)).toEqual({ state: 'waiting' })
    // No stream of it waits for work yet: the run's stream serves its run only, and isn't told.
    expect(pool.update(workerId, undefined, undefined, true)).toBe(true)
    expect(updates(running)).toBe(0)
    // The stream it opens beside the run is told at once.
    const waiting = connect(pool, { ...naming, sideBySide: true })
    expect(last(waiting, 'update').value).toMatchObject({ anyway: true })
    expect(updates(running)).toBe(0)
    expect(pool.updateOf(workerId)).toEqual({ state: 'started' })
    // Told: it can't be taken back, and anyway again is no second telling.
    expect(pool.cancelUpdate(workerId)).toBe(false)
    pool.update(workerId, undefined, undefined, true)
    expect(updates(waiting)).toBe(1)
  })

  it('asks a worker of 0.3.4 or before to update as it connects, holding its tasks, and names its own once it takes it', async () => {
    const { pool } = home({}, { release: '1.1.0' })
    const call = connect(pool, updatable)
    // Asked as it connects, as the person's Update was: its updater takes the newest release, ignoring the one named.
    expect(last(call, 'update').value).toMatchObject({ release: '1.1.0', anyway: false })
    said(call, AgentWorkerUpdateOutcome.WAITING)
    expect(pool.updateOf(workerId)).toEqual({ state: 'waiting' })
    // While it waits, no new task starts there, so nothing keeps its updater from moving.
    expect(pool.list(projectId)[0]).toMatchObject({ busy: true })
    // Anyway asks it again, as Update would, never forced: its updater waits for its runs whatever it's told.
    pool.update(workerId, undefined, undefined, true)
    expect(last(call, 'update').value.anyway).toBe(false)
    call.emit('close')
    // Back on the newest release, whose updater takes its home's: named again, at once.
    const back = connect(pool, { ...naming, release: '1.2.0' })
    expect(last(back, 'update').value).toMatchObject({ release: '1.1.0' })
  })

  it('takes a task on a worker of 0.3.4 or before that says it has nothing newer, until it connects again', async () => {
    const { pool } = home({}, { release: '1.1.0' })
    const call = connect(pool, updatable)
    said(call, AgentWorkerUpdateOutcome.CURRENT, { version: '1.0.0' })
    // Nothing it can move to: held no longer, as it couldn't be anything but stuck.
    expect(pool.updateOf(workerId)).toMatchObject({ state: 'current' })
    expect(pool.list(projectId)[0]).toMatchObject({ busy: false })
  })

  it('is named again as a worker connects anew, not on each stream it opens within its lease', () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] })
    const restore = withWorkerLeavingGrace(1_000)
    try {
      const { pool } = home({}, { release: '1.1.0' })
      const call = connect(pool, naming)
      said(call, AgentWorkerUpdateOutcome.FAILED, { message: 'Release 1.1.0 isn’t published for this worker.' })
      call.emit('close')
      // Back within its lease, on the release it ran: the failure stands, and nothing is asked again.
      const again = connect(pool, naming)
      expect(updates(again)).toBe(0)
      expect(pool.updateOf(workerId)).toMatchObject({ state: 'failed' })
      again.emit('close')
      vi.advanceTimersByTime(1_001)
      // Gone, and connected anew: named again.
      expect(updates(connect(pool, naming))).toBe(1)
    } finally {
      restore()
    }
  })

  it('is named again to one that came back from its update on another release, as an older updater took the newest', () => {
    const { pool } = home({}, { release: '1.2.0' })
    const call = connect(pool, naming)
    said(call, AgentWorkerUpdateOutcome.STARTED)
    call.emit('close')
    const back = connect(pool, { ...naming, release: '1.3.0' })
    expect(last(back, 'update').value.release).toBe('1.2.0')
    expect(pool.updateOf(workerId)).toEqual({ state: 'started' })
  })
})
