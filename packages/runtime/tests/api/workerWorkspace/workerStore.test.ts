import { chmod, link, mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout as pause } from 'node:timers/promises'
import { Effect } from 'effect'

import { AgentRunOutcome, DiagnosticOutcome, type AgentRunExit, type DiagnosticLog, type DiagnosticResult } from '@althar/worker-protocol'
import { describe, expect, it } from 'vitest'

import { openWorkerStore as open, withWorkerStore } from '../../../src/api/workerWorkspace/store'
import { workerTestDirectory as temporary } from '../../support/workerTestFiles'

const workspaceId = `home_${'1'.repeat(32)}`
const otherWorkspace = `home_${'2'.repeat(32)}`
const fingerprint = 'a'.repeat(64)
const otherFingerprint = 'b'.repeat(64)
const openWorkerStore = (profile: string, workspace: string, now = () => 10_000) => open(profile, workspace, now)
const result = (attemptId: string, fence: string, outcome: DiagnosticOutcome = DiagnosticOutcome.SUCCEEDED): DiagnosticResult => ({
  $typeName: 'althar.worker.v1.DiagnosticResult',
  attemptId,
  fence,
  outcome,
  output: outcome === DiagnosticOutcome.UNKNOWN ? new Uint8Array() : Buffer.from('Linux\n'),
})

describe('the private worker ledger', () => {
  it('lets operator reads wait for a writer and reports a ledger that remains busy', async () => {
    const profile = temporary()
    const first = await openWorkerStore(profile, workspaceId)
    let attempt: string
    try {
      attempt = first.enqueue(first.enroll(fingerprint))
    } finally {
      first.close()
    }
    const writer = new DatabaseSync(join(profile, 'workers', 'ledger.sqlite'))
    const read = () => Effect.runPromise(withWorkerStore(profile, workspaceId, (store) => store.log(attempt, 0)))
    try {
      writer.exec('BEGIN EXCLUSIVE')
      let returned = false
      const reading = read().finally(() => {
        returned = true
      })
      await pause(90)
      expect(returned).toBe(false)
      writer.exec('COMMIT')
      await expect(reading).resolves.toMatchObject({ attemptId: attempt, state: 'queued', nextOffset: 0 })
      writer.exec('BEGIN EXCLUSIVE')
      await expect(read()).rejects.toThrow('The worker ledger is busy')
      writer.exec('COMMIT')
      let reads = 0
      let released: Promise<void> | undefined
      try {
        const recovered = Effect.runPromise(
          withWorkerStore(profile, workspaceId, (store) => {
            if (++reads === 1) {
              writer.exec('BEGIN EXCLUSIVE')
              released = pause(75).then(() => writer.exec('COMMIT'))
            }
            return store.log(attempt, 0)
          }),
        )
        await expect(recovered).resolves.toMatchObject({ attemptId: attempt, state: 'queued' })
        expect(reads).toBeGreaterThan(1)
      } finally {
        await released
      }
      await expect(Effect.runPromise(withWorkerStore(profile, otherWorkspace, () => undefined))).rejects.toThrow(
        'belongs to another workspace',
      )
    } finally {
      writer.close()
    }
  })

  it('fences agent placement across store restarts until the original worker confirms its stop', async () => {
    const profile = temporary()
    const first = await openWorkerStore(profile, workspaceId)
    const run = {
      runId: `war_${'3'.repeat(32)}`,
      projectId: `proj_${'4'.repeat(32)}`,
      folderId: `ws_${'5'.repeat(32)}`,
      providerId: 'codex',
    }
    const worker = first.enroll(fingerprint)
    const other = first.enroll(otherFingerprint)
    const journal = `wjn_${'6'.repeat(32)}`
    const otherJournal = `wjn_${'7'.repeat(32)}`
    try {
      expect(first.agents.begin(worker, run)).toBe(false)
      expect(first.agents.bind(worker, journal)).toBe(true)
      expect(first.agents.bind(other, otherJournal)).toBe(true)
      expect(first.agents.begin(worker, run)).toBe(false)
      expect(first.enroll(fingerprint, run.projectId)).toBe(worker)
      expect(first.enroll(otherFingerprint, run.projectId)).toBe(other)
      expect(first.agents.permits(worker, run.projectId)).toBe(true)
      expect(first.agents.begin(worker, run)).toBe(true)
      expect(first.agents.permitsRun(worker, run.runId)).toBe(true)
      expect(first.agents.permitsRun(other, run.runId)).toBe(false)
      expect(() => first.enqueue(worker)).toThrow('no outstanding')
      first.unassign(worker, run.projectId)
      expect(first.agents.permits(worker, run.projectId)).toBe(false)
      expect(first.enroll(fingerprint, run.projectId)).toBe(worker)
    } finally {
      first.close()
    }
    const reopened = await openWorkerStore(profile, workspaceId)
    try {
      expect(reopened.agents.outstanding(worker)).toEqual([run])
      // What the workspace keeps of the run's folder, to take it up after a restart: kept while it is outstanding.
      expect(reopened.folders.keep(run.runId, '{"entries":[]}')).toBe(true)
      expect(reopened.folders.of(worker, run.runId)).toBe('{"entries":[]}')
      expect(reopened.folders.of(other, run.runId)).toBeUndefined()
      expect(reopened.agents.permits(worker, run.projectId)).toBe(true)
      expect(reopened.agents.permitsRun(worker, run.runId)).toBe(false)
      expect(reopened.agents.bind(worker, `wjn_${'8'.repeat(32)}`)).toBe(false)
      expect(reopened.agents.bind(worker, journal)).toBe(true)
      const replaced = { ...run, runId: `war_${'9'.repeat(32)}` }
      expect(reopened.agents.begin(other, replaced)).toBe(false)
      const stopped: AgentRunExit = {
        $typeName: 'althar.worker.v1.AgentRunExit',
        problem: '',
        workerBusy: false,
        runId: run.runId,
        outcome: AgentRunOutcome.STOPPED,
      }
      expect(reopened.agents.finish(other, stopped)).toBe(false)
      expect(reopened.agents.finish(worker, { ...stopped, outcome: AgentRunOutcome.UNCONFIRMED })).toBe(false)
      // One its worker stopped keeping is said so past its end, until its task opens again.
      reopened.folders.lose(run.runId)
      expect(reopened.agents.finish(worker, stopped)).toBe(true)
      expect(reopened.agents.outstanding(worker)).toEqual([])
      expect(reopened.agents.ranHere!(worker, run.folderId)).toBe(true)
      expect(reopened.agents.ranHere!(other, run.folderId)).toBe(false)
      expect(reopened.folders.lost().map(({ runId, workerId }) => ({ runId, workerId }))).toEqual([{ runId: run.runId, workerId: worker }])
      reopened.folders.forget(run.runId)
      expect(reopened.folders.lost()).toEqual([])
      expect(reopened.agents.begin(other, replaced)).toBe(true)
      expect(reopened.agents.permitsRun(other, replaced.runId)).toBe(true)
    } finally {
      reopened.close()
    }
  })

  it('requires a current enrollment and records exactly one grant across concurrent store handles', async () => {
    const profile = temporary()
    let clock = 1000
    const first = await openWorkerStore(profile, workspaceId, () => clock)
    const other = await openWorkerStore(profile, workspaceId, () => clock)
    try {
      const worker = first.enroll(fingerprint)
      expect(other.enroll(fingerprint)).toBe(worker)
      expect(other.workerForCertificate(fingerprint)).toBe(worker)
      const stranger = other.enroll(otherFingerprint)
      expect(first.next(stranger)).toBeUndefined()
      expect(first.workerForCertificate('missing')).toBeUndefined()
      expect(() => first.enqueue('missing')).toThrow('no outstanding')
      const attempt = first.enqueue(worker)
      expect(first.result(attempt)).toMatchObject({ state: 'queued', output: null })
      expect(() => other.enqueue(worker)).toThrow('no outstanding')
      const offer = first.next(worker)!
      expect(offer).toMatchObject({ attemptId: attempt, claimableForMs: 15000 })
      clock += 200
      expect(other.next(worker)).toEqual({ ...offer, claimableForMs: 14800 })
      expect(first.claim(stranger, attempt, offer.fence)).toBe(0)
      expect(first.claim(worker, attempt, 'wrong fence')).toBe(0)
      expect(first.complete(worker, result(attempt, offer.fence))).toBe(false)
      expect(other.claim(worker, attempt, offer.fence)).toBe(14800)
      expect(first.claim(worker, attempt, offer.fence)).toBe(0)
      expect(first.next(worker)).toEqual({ ...offer, claimableForMs: 0 })
      expect(first.complete(stranger, result(attempt, offer.fence))).toBe(false)
      expect(first.complete(worker, result(attempt, 'wrong fence'))).toBe(false)
      expect(other.complete(worker, result(attempt, offer.fence))).toBe(true)
      expect(first.complete(worker, result(attempt, offer.fence))).toBe(false)
      expect(first.next(worker)).toBeUndefined()
      expect(first.result(attempt)).toMatchObject({ output: 'Linux\n', state: 'succeeded' })
      expect(() => first.result('missing')).toThrow('No worker run')
    } finally {
      first.close()
      other.close()
    }
    const reopened = await openWorkerStore(profile, workspaceId)
    try {
      expect(reopened.workerForCertificate(fingerprint)).toMatch(/^wrk_/)
    } finally {
      reopened.close()
    }
    await expect(openWorkerStore(profile, otherWorkspace)).rejects.toThrow('another workspace')
  })

  it('offers project commands only to capable workers and fences cancellation', async () => {
    const profile = temporary()
    const store = await openWorkerStore(profile, workspaceId)
    const operator = await openWorkerStore(profile, workspaceId)
    try {
      const worker = store.enroll(fingerprint)
      const command = { projectId: `proj_${'1'.repeat(32)}`, commandName: 'check' }
      expect(() => operator.cancel(`wpr_${'f'.repeat(32)}`)).toThrow('No project run')
      const queued = operator.enqueue(worker, command)
      expect(store.next(worker)).toBeUndefined()
      expect(() => store.enqueue(worker)).toThrow('no outstanding')
      expect(operator.cancel(queued).state).toBe('cancelled')
      expect(store.next(worker, true)).toBeUndefined()

      const attempt = operator.enqueue(worker, command)
      const offer = store.next(worker, true)!
      expect(offer.projectCommand).toMatchObject(command)
      expect(store.claim(worker, attempt, offer.fence, 2000)).toBeGreaterThan(0)
      expect(store.complete(worker, result(attempt, offer.fence, DiagnosticOutcome.CANCELLED))).toBe(false)
      expect(operator.cancel(attempt)).toMatchObject({ state: 'claimed', cancellationRequested: true })
      expect(() => operator.enqueue(worker, command)).toThrow('no outstanding')
      expect(store.cancellationRequested(worker, attempt, 'other')).toBe(false)
      expect(store.cancellationRequested(worker, attempt, offer.fence)).toBe(true)
      expect(store.renew(worker, attempt, offer.fence, 2000)).toBe(0)
      expect(store.complete(worker, result(attempt, offer.fence, DiagnosticOutcome.CANCELLED))).toBe(true)
      expect(store.result(attempt).state).toBe('cancelled')
      expect(store.next(worker, true)).toBeUndefined()
    } finally {
      operator.close()
      store.close()
    }
  })

  it('says a write that returns a row was busy while another connection reads, rather than return a row it took back', async () => {
    const profile = temporary()
    const store = await openWorkerStore(profile, workspaceId)
    const reader = new DatabaseSync(join(profile, 'workers', 'ledger.sqlite'))
    // As `worker-result` and `worker-log` hold the ledger while they read it: the workspace's write can't commit meanwhile.
    const reading = <A>(write: () => A): A => {
      reader.exec('BEGIN')
      reader.prepare('SELECT count(*) FROM worker_enrollment').get()
      try {
        return write()
      } finally {
        reader.exec('COMMIT')
      }
    }
    const busy = { errcode: 5, message: 'database is locked' }
    const run = {
      runId: `war_${'3'.repeat(32)}`,
      projectId: `proj_${'4'.repeat(32)}`,
      folderId: `ws_${'5'.repeat(32)}`,
      providerId: 'codex',
    }
    const journal = `wjn_${'6'.repeat(32)}`
    const command = { projectId: run.projectId, commandName: 'check' }
    try {
      const worker = store.enroll(fingerprint, run.projectId)
      expect(() => reading(() => store.agents.bind(worker, journal))).toThrow(expect.objectContaining(busy))
      expect(store.agents.begin(worker, run)).toBe(false)
      expect(store.agents.bind(worker, journal)).toBe(true)
      expect(() => reading(() => store.agents.begin(worker, run))).toThrow(expect.objectContaining(busy))
      expect(store.agents.outstanding(worker)).toEqual([])
      expect(store.agents.begin(worker, run)).toBe(true)
      const exited = { $typeName: 'althar.worker.v1.AgentRunExit', problem: '', workerBusy: false, runId: run.runId, exitCode: 0 } as const
      expect(store.agents.finish(worker, { ...exited, outcome: AgentRunOutcome.EXITED })).toBe(true)

      expect(() => reading(() => store.enqueue(worker, command))).toThrow(expect.objectContaining(busy))
      expect(store.next(worker, true)).toBeUndefined()
      const attempt = store.enqueue(worker, command)
      expect(() => reading(() => store.next(worker, true))).toThrow(expect.objectContaining(busy))
      expect(store.result(attempt).state).toBe('queued')
      const { fence } = store.next(worker, true)!
      expect(() => reading(() => store.claim(worker, attempt, fence, 2000))).toThrow(expect.objectContaining(busy))
      expect(store.result(attempt).state).toBe('offered')
      expect(store.claim(worker, attempt, fence, 2000)).toBeGreaterThan(0)
      expect(() => reading(() => store.renew(worker, attempt, fence, 2000))).toThrow(expect.objectContaining(busy))
      expect(store.renew(worker, attempt, fence, 2000)).toBeGreaterThan(0)
      expect(() => reading(() => store.cancel(attempt))).toThrow(expect.objectContaining(busy))
      expect(store.cancellationRequested(worker, attempt, fence)).toBe(false)
      expect(store.cancel(attempt)).toMatchObject({ state: 'claimed', cancellationRequested: true })
    } finally {
      reader.close()
      store.close()
    }
  })

  it('records an agent run’s end and the folder it kept together, or neither', async () => {
    const profile = temporary()
    const store = await openWorkerStore(profile, workspaceId)
    const other = new DatabaseSync(join(profile, 'workers', 'ledger.sqlite'))
    const run = {
      runId: `war_${'3'.repeat(32)}`,
      projectId: `proj_${'4'.repeat(32)}`,
      folderId: `ws_${'5'.repeat(32)}`,
      providerId: 'codex',
    }
    const exited: AgentRunExit = {
      $typeName: 'althar.worker.v1.AgentRunExit',
      problem: '',
      workerBusy: false,
      runId: run.runId,
      outcome: AgentRunOutcome.EXITED,
      exitCode: 0,
    }
    const folders = () => (other.prepare('SELECT count(*) AS kept FROM agent_worker_folder').get() as { kept: number }).kept
    try {
      const worker = store.enroll(fingerprint, run.projectId)
      expect(store.agents.bind(worker, `wjn_${'6'.repeat(32)}`)).toBe(true)
      expect(store.agents.begin(worker, run)).toBe(true)
      expect(store.folders.keep(run.runId, '{"entries":[]}')).toBe(true)
      // The second of its two writes refused, as a ledger busy between them would refuse it: the first is undone with it.
      other.exec(`CREATE TRIGGER held BEFORE DELETE ON agent_worker_folder BEGIN SELECT RAISE(ABORT, 'The folder is held.'); END`)
      expect(() => store.agents.finish(worker, exited)).toThrow('The folder is held.')
      expect(store.agents.outstanding(worker)).toEqual([run])
      expect(folders()).toBe(1)
      other.exec('DROP TRIGGER held')
      expect(store.agents.finish(worker, exited)).toBe(true)
      expect(store.agents.outstanding(worker)).toEqual([])
      expect(folders()).toBe(0)
    } finally {
      other.close()
      store.close()
    }
  })

  it('reconciles expired offers and closes outstanding records on revocation', async () => {
    const profile = temporary()
    let clock = 1000
    const store = await openWorkerStore(profile, workspaceId, () => clock)
    try {
      const worker = store.enroll(fingerprint)
      const attempt = store.enqueue(worker)
      const offer = store.next(worker)!
      clock += 15000
      expect(store.claim(worker, attempt, offer.fence)).toBe(0)
      expect(store.next(worker)?.claimableForMs).toBe(0)
      expect(store.complete(worker, result(attempt, offer.fence, DiagnosticOutcome.UNKNOWN))).toBe(true)
      expect(store.result(attempt).state).toBe('unknown')
      const revokedAttempt = store.enqueue(worker)
      const revokedOffer = store.next(worker)!
      expect(store.claim(worker, revokedAttempt, revokedOffer.fence)).toBe(15000)
      expect(() => store.revoke('missing')).toThrow('No worker')
      store.revoke(worker)
      expect(store.workerForCertificate(fingerprint)).toBeUndefined()
      expect(store.renew(worker, revokedAttempt, revokedOffer.fence, 2000)).toBe(0)
      expect(() => store.enroll(fingerprint)).toThrow('revoked')
      expect(store.complete(worker, result(revokedAttempt, revokedOffer.fence))).toBe(false)
      expect(store.result(revokedAttempt).state).toBe('unknown')
    } finally {
      store.close()
    }
  })

  it('renews only a live, claimed lease with the original worker and fence', async () => {
    let clock = 1000
    const profile = temporary()
    const store = await openWorkerStore(profile, workspaceId, () => clock)
    try {
      const worker = store.enroll(fingerprint)
      const stranger = store.enroll(otherFingerprint)
      const attempt = store.enqueue(worker)
      const offer = store.next(worker)!
      expect(store.renew(worker, attempt, offer.fence, 2000)).toBe(0)
      expect(store.claim(worker, attempt, offer.fence, 2000)).toBe(2000)
      clock += 1000
      expect(store.renew(stranger, attempt, offer.fence, 2000)).toBe(0)
      expect(store.renew(worker, attempt, 'wrong fence', 2000)).toBe(0)
      expect(store.renew(worker, attempt, offer.fence, 3000)).toBe(2000)
      clock = 3000
      expect(store.renew(worker, attempt, offer.fence, 300)).toBe(300)
      clock = 3300
      expect(store.renew(worker, attempt, offer.fence, 2000)).toBe(0)
      expect(store.next(worker)?.claimableForMs).toBe(0)
      expect(store.complete(worker, result(attempt, offer.fence, DiagnosticOutcome.UNKNOWN))).toBe(true)
      expect(store.renew(worker, attempt, offer.fence, 2000)).toBe(0)
    } finally {
      store.close()
    }
  })

  it('upgrades the existing ledger additively and keeps exact log bytes across restart', async () => {
    let clock = 1000
    const profile = temporary()
    const legacy = await openWorkerStore(profile, workspaceId, () => clock)
    const worker = legacy.enroll(fingerprint)
    const attempt = legacy.enqueue(worker)
    legacy.close()
    const sqlite = new DatabaseSync(join(profile, 'workers', 'ledger.sqlite'))
    sqlite.exec('DROP TABLE diagnostic_log')
    sqlite.close()

    const makeLog = (offset: number, output: Uint8Array, fence: string): DiagnosticLog => ({
      $typeName: 'althar.worker.v1.DiagnosticLog',
      attemptId: attempt,
      fence,
      offset,
      output,
    })
    const store = await openWorkerStore(profile, workspaceId, () => clock)
    try {
      expect(store.result(attempt).state).toBe('queued')
      expect(store.log(attempt, 0)).toMatchObject({ state: 'queued', offset: 0, nextOffset: 0, bytesBase64: '' })
      const stranger = store.enroll(otherFingerprint)
      const offer = store.next(worker)!
      const one = makeLog(0, Uint8Array.of(0xe2, 0), offer.fence)
      expect(store.appendLog(worker, one)).toBe(false)
      expect(store.claim(worker, attempt, offer.fence, 2000)).toBe(2000)
      expect(store.appendLog(stranger, one)).toBe(false)
      expect(store.appendLog(worker, { ...one, fence: 'wrong fence' })).toBe(false)
      expect(store.appendLog(worker, { ...one, offset: 1 })).toBe(false)
      expect(store.appendLog(worker, { ...one, offset: -1 })).toBe(false)
      expect(store.appendLog(worker, { ...one, offset: NaN })).toBe(false)
      expect(store.appendLog(worker, { ...one, offset: 1024 })).toBe(false)
      expect(store.appendLog(worker, { ...one, output: new Uint8Array(257) })).toBe(false)
      expect(store.appendLog(worker, { ...one, output: new Uint8Array() })).toBe(false)
      expect(store.appendLog(worker, one)).toBe(true)
      expect(store.appendLog(worker, one)).toBe(false)
      expect(store.appendLog(worker, makeLog(2, Uint8Array.of(0x80, 0xff), offer.fence))).toBe(true)
      const log = store.log(attempt, 1)
      expect(log).toMatchObject({ state: 'claimed', offset: 1, nextOffset: 4 })
      expect(Buffer.from(log.bytesBase64, 'base64')).toEqual(Buffer.of(0, 0x80, 0xff))
      expect(() => store.log(attempt, 5)).toThrow('outside')
      expect(() => store.log(attempt, -1)).toThrow('outside')
      expect(() => store.log(attempt, 0.5)).toThrow('outside')
      expect(() => store.log('missing', 0)).toThrow('No worker run')
      clock += 2000
      expect(store.appendLog(worker, makeLog(4, Uint8Array.of(1), offer.fence))).toBe(false)
      store.revoke(worker)
      expect(store.appendLog(worker, makeLog(4, Uint8Array.of(1), offer.fence))).toBe(false)
    } finally {
      store.close()
    }
    const reopened = await openWorkerStore(profile, workspaceId)
    try {
      const log = reopened.log(attempt, 0)
      expect(log).toMatchObject({ state: 'unknown', offset: 0, nextOffset: 4 })
      expect(Buffer.from(log.bytesBase64, 'base64')).toEqual(Buffer.of(0xe2, 0, 0x80, 0xff))
      expect(reopened.log(attempt, 4).bytesBase64).toBe('')
    } finally {
      reopened.close()
    }
  })

  it('lists each enrolled worker with its projects, in the order it was enrolled, until it is revoked', async () => {
    const store = await openWorkerStore(temporary(), workspaceId)
    try {
      expect(store.workers()).toEqual([])
      const first = store.enroll(fingerprint, `proj_${'4'.repeat(32)}`)
      store.enroll(fingerprint, `proj_${'3'.repeat(32)}`)
      const second = store.enroll(otherFingerprint)
      expect(store.workers()).toEqual([
        { workerId: first, projectIds: [`proj_${'3'.repeat(32)}`, `proj_${'4'.repeat(32)}`] },
        { workerId: second, projectIds: [] },
      ])
      store.revoke(first)
      expect(store.workers()).toEqual([{ workerId: second, projectIds: [] }])
    } finally {
      store.close()
    }
  })

  it('refuses an invalid workspace or ledger path outside the private profile', async () => {
    const profile = temporary()
    await expect(openWorkerStore(profile, 'invalid')).rejects.toThrow('initialized workspace')
    const first = await openWorkerStore(profile, workspaceId)
    first.close()
    const ledger = join(profile, 'workers', 'ledger.sqlite')
    if (process.platform !== 'win32') {
      await chmod(ledger, 0o644)
      await expect(openWorkerStore(profile, workspaceId)).rejects.toThrow('private file')
      await chmod(ledger, 0o600)
    }
    const other = temporary()
    await mkdir(join(other, 'workers'), { mode: 0o700 })
    await link(ledger, join(other, 'workers', 'ledger.sqlite'))
    await expect(openWorkerStore(other, workspaceId)).rejects.toThrow('private file')
  })
})

describe('when the ledger last saw each worker', () => {
  it('tells one that has never connected from one that left, and since when', async () => {
    let clock = 20_000
    const store = await openWorkerStore(temporary(), workspaceId, () => clock)
    try {
      const added = store.enrollNamed(fingerprint, 'hermes-box', 'hermes-box')
      expect(store.workers().find((one) => one.workerId === added)?.seen).toBeNull()
      clock = 21_000
      store.seen(added, 'connected')
      expect(store.workers().find((one) => one.workerId === added)?.seen).toEqual({ connectedAt: 21_000 })
      clock = 25_000
      store.seen(added, 'disconnected')
      expect(store.workers().find((one) => one.workerId === added)?.seen).toEqual({ connectedAt: 21_000, leftAt: 25_000 })
      // Leaving again keeps when it first left; connecting again starts over.
      clock = 26_000
      store.seen(added, 'disconnected')
      expect(store.workers().find((one) => one.workerId === added)?.seen).toEqual({ connectedAt: 21_000, leftAt: 25_000 })
      clock = 30_000
      store.seen(added, 'connected')
      expect(store.workers().find((one) => one.workerId === added)?.seen).toEqual({ connectedAt: 30_000 })
    } finally {
      store.close()
    }
  })

  it('says nothing of a worker enrolled before it kept this, or by command, until it connects', async () => {
    const profile = temporary()
    const before = await openWorkerStore(profile, workspaceId, () => 20_000)
    const byCommand = before.enroll(fingerprint)
    before.close()
    // The ledger kept these from the first open on; a worker enrolled by command has no profile to date it by.
    const store = await openWorkerStore(profile, workspaceId, () => 40_000)
    try {
      expect(store.workers().find((one) => one.workerId === byCommand)).not.toHaveProperty('seen')
      store.seen(byCommand, 'connected')
      expect(store.workers().find((one) => one.workerId === byCommand)?.seen).toEqual({ connectedAt: 40_000 })
    } finally {
      store.close()
    }
  })

  it('keeps nothing for a worker it doesn’t know or removed', async () => {
    const store = await openWorkerStore(temporary(), workspaceId)
    try {
      const added = store.enrollNamed(fingerprint, 'hermes-box', null)
      store.revoke(added)
      store.seen(added, 'connected')
      store.seen(`wrk_${'f'.repeat(32)}`, 'connected')
      expect(store.workers()).toEqual([])
    } finally {
      store.close()
    }
  })
})
