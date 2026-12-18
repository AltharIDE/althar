import { createHash } from 'node:crypto'
import { status } from '@grpc/grpc-js'
import { describe, expect, it, vi } from 'vitest'

import type { BringingBack, WorkerBrought } from '../../src/agentRuns/agentBrought.ts'
import type { AgentRunLedger } from '../../src/agentRuns/agentRuns.ts'
import { AgentRunOutcome } from '../../src/index.ts'
import { connect, ended, home, last, projectId, send, folderId, type Call } from './worker.ts'

/*
 * A run the worker came back without, as its home reconciles it: where the workspace kept what it last took of the run's
 * folder, the worker sends what the folder holds since, and its end is recorded, so the folder goes, only once all of it
 * landed. A worker that doesn't say it sends that is asked for nothing; one whose project no longer grants it the run
 * lands nothing, its stop recorded all the same.
 */

const runId = `war_${'2'.repeat(32)}`
const base = 'a'.repeat(40)
const digest = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest()
const patch = Buffer.from('diff --git a/notes.md b/notes.md\n')

/** A workspace that kept the run's folder, asking for its one checkout, and what each try handed it. */
const reconciling = (
  given: Partial<AgentRunLedger> = {},
  lands: (brought: WorkerBrought, permitted?: () => boolean) => boolean = (brought) => brought.kind === 'whole',
  asks: (bringing: BringingBack) => Promise<BringingBack | undefined> | BringingBack | undefined = (bringing) => bringing,
) => {
  const memory = home(given)
  memory.outstanding.push({ projectId, providerId: 'codex', folderId, runId })
  const taken: Array<WorkerBrought['kind']> = []
  const lost: Array<string> = []
  memory.pool.keepRuns({
    wants: () => undefined,
    taken: () => undefined,
    lost: (_worker, run) => void lost.push(run),
    bringBack: () =>
      asks({
        asked: [{ folderId: '', directory: '', baseTree: base, baseHead: base }],
        take: async (brought, permitted) => {
          taken.push(brought.kind)
          return lands(brought, permitted)
        },
      }),
  })
  return { ...memory, taken, lost }
}

/** The checkout's changes, as the worker sends them: its snapshot, then its patch. */
const changes = (call: Call) => {
  snapshot(call)
  send(call, { case: 'patch', value: { runId, data: patch } })
}
const snapshot = (call: Call) =>
  send(call, {
    case: 'snapshot',
    value: {
      runId,
      tree: 'c'.repeat(40),
      head: base,
      size: patch.byteLength,
      sha256: digest(patch),
      commitsSha256: digest(Buffer.alloc(0)),
    },
  })
const exit = (call: Call) => send(call, { case: 'exit', value: { runId, outcome: AgentRunOutcome.STOPPED } })

describe('a run its worker came back without', () => {
  it('has what its folder holds since the workspace’s last checkpoint come back before its end is recorded', async () => {
    const { pool, finished, taken } = reconciling()
    const call = connect(pool, { bringsHome: true })
    expect(last(call, 'reconcile').value.checkouts).toMatchObject([{ baseTree: base, baseHead: base }])
    changes(call)
    exit(call)
    await vi.waitFor(() => expect(finished.map((one) => one.runId)).toEqual([runId]))
    expect(taken).toEqual(['whole'])
    expect(call.ended).toBe(true)
  })

  it('stays on its worker, its end not recorded, where not all of it came or landed', async () => {
    for (const answer of [(call: Call) => changes(call), () => undefined]) {
      const { pool, finished, taken } = reconciling({}, () => false)
      const call = connect(pool, { bringsHome: true })
      answer(call)
      exit(call)
      await vi.waitFor(() => expect(ended(call)).toMatchObject([{ code: status.UNAVAILABLE }]))
      expect(finished).toEqual([])
      expect(taken).toHaveLength(1)
    }
  })

  it('asks a worker that doesn’t say it sends its folder back for nothing, its end recorded as it says it', () => {
    const { pool, finished, taken } = reconciling()
    const call = connect(pool)
    expect(last(call, 'reconcile').value.checkouts).toEqual([])
    expect(taken).toEqual(['older'])
    exit(call)
    expect(finished.map((one) => one.runId)).toEqual([runId])
  })

  it('lands nothing once its project no longer grants its worker the run, before it comes back or as its changes come', () => {
    const before = reconciling({ permitsRun: () => false })
    const call = connect(before.pool, { bringsHome: true })
    expect(last(call, 'reconcile').value.checkouts).toEqual([])
    expect(before.taken).toEqual(['withdrawn'])
    exit(call)
    expect(before.finished.map((one) => one.runId)).toEqual([runId])

    let granted = true
    const during = reconciling({ permitsRun: () => granted })
    const second = connect(during.pool, { bringsHome: true })
    snapshot(second)
    granted = false
    send(second, { case: 'patch', value: { runId, data: patch } })
    exit(second)
    expect(during.taken).toEqual(['withdrawn'])
    expect(during.finished.map((one) => one.runId)).toEqual([runId])
    expect(ended(second)).toEqual([])
  })

  it('refuses what it wasn’t asked for', () => {
    const { pool, finished } = reconciling()
    const call = connect(pool, { bringsHome: true })
    send(call, { case: 'fileListing', value: { file: { runId, fileId: `wfl_${'9'.repeat(32)}` } } })
    expect(ended(call)).toEqual([
      { code: status.INVALID_ARGUMENT, message: 'The worker sent changes of its run the workspace didn’t ask for.' },
    ])
    expect(finished).toEqual([])
  })

  it('is asked once the workspace knows where its copy stands, and again later where it couldn’t read that', async () => {
    const later = reconciling({}, undefined, (bringing) => Promise.resolve(bringing))
    const call = connect(later.pool, { bringsHome: true })
    await vi.waitFor(() => expect(last(call, 'reconcile').value.checkouts).toHaveLength(1))

    const unread = reconciling({}, undefined, () => Promise.reject(new Error('The disk is gone.')))
    const second = connect(unread.pool, { bringsHome: true })
    await vi.waitFor(() =>
      expect(ended(second)).toEqual([
        {
          code: status.UNAVAILABLE,
          message: 'The workspace couldn’t read what it has of the task’s folder: it asks again as the worker comes back.',
        },
      ]),
    )
  })

  it('stays on its worker where the stream ends before the worker says how the run ended', async () => {
    const { pool, finished, taken } = reconciling()
    const call = connect(pool, { bringsHome: true })
    snapshot(call)
    call.emit('close')
    await vi.waitFor(() => expect(taken).toEqual(['short']))
    expect(finished).toEqual([])
  })
})
