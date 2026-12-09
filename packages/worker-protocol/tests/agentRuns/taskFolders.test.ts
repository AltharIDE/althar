import { createHash } from 'node:crypto'
import { status } from '@grpc/grpc-js'
import { describe, expect, it } from 'vitest'

import { SET_ASIDE_MOST, validBranchName, type WorkerCheckout } from '../../src/agentRuns/agentCheckout.ts'
import { connect, current, ended, home, kinds, last, projectId, send, workerId, folderId } from './worker.ts'

/*
 * A worker that keeps task folders owns the task it runs (ADR-103): a start names the task's own folder, which it keeps
 * across the task's runs and brings to the send in place, saying it did; its home tells it which folders to keep, and it
 * lets the rest go; and the task's branch goes up from there, with the sign-in its home lends.
 */

const capabilities = [{ projectId, providerId: 'claude-code', folderRuns: true, keptHelpers: true }]
const url = 'https://github.com/AltharIDE/althar.git'
const head = 'a'.repeat(40)
/** A worker of the release before: version 2, fetching from the code host, its folders a run's. */
const fetching = { ...current, fetchesFromCodeHost: true } as const
/** A worker of this release, which keeps each task's folder too. */
const keeping = { ...fetching, keepsTaskFolders: true } as const

const nothing: WorkerCheckout = {
  size: 0,
  sha256: createHash('sha256').digest(),
  head,
  remote: { url, have: [head] },
  contents: async function* () {},
}

const settle = async () => {
  for (let turn = 0; turn < 20; turn++) await Promise.resolve()
}

/** Opens a task's folder on the worker, as the workspace does, and says it ready as the worker would. */
const opened = async (
  hello: typeof keeping | typeof fetching,
  ready: { readonly kept?: boolean; readonly setAside?: Array<{ workspaceId: string; commit: string; runId: string }> } = {},
  checkout: WorkerCheckout = nothing,
) => {
  const { pool } = home()
  const call = connect(pool, { ...hello, capabilities })
  const opening = pool.start(workerId, { projectId, providerId: '', folderId }, { checkout, keep: true, taskFolder: true })
  void opening.catch(() => undefined)
  await settle()
  const start = last(call, 'start').value
  send(call, { case: 'ready', value: { runId: start.runId, workspacePath: `/private/worker/${folderId}.task`, ...ready } })
  return { pool, call, start, opening }
}

describe('a task’s folder on a worker that keeps them', () => {
  it('is named in the start, and opens as the worker kept it, its setup not run again', async () => {
    const { start, opening } = await opened(keeping, { kept: true })
    expect(start.taskFolder).toBe(true)
    // What the workspace has goes all the same: the worker brings the folder to it.
    expect(start.source).toMatchObject({ head })
    const process = await opening
    expect(process.kept).toBe(true)
    expect(process.pushBranch).toBeTypeOf('function')
  })

  it('is a run’s own folder on an older worker, which can’t push from it', async () => {
    const { start, opening } = await opened(fetching)
    expect(start.taskFolder).toBe(false)
    const process = await opening
    expect(process.kept).toBeUndefined()
    expect(process.pushBranch).toBeUndefined()
  })

  it('names the commits the workspace has of the folder’s work, and hears what the worker set aside, this run’s and earlier ones’', async () => {
    const known = ['b'.repeat(40), 'c'.repeat(40)]
    const [now, before] = ['war_' + 'a'.repeat(32), 'war_' + 'b'.repeat(32)]
    const { start, opening } = await opened(
      keeping,
      {
        kept: true,
        setAside: [
          { workspaceId: '', commit: 'd'.repeat(40), runId: now },
          // An earlier run's, which never came back: said again until the workspace has it.
          { workspaceId: '', commit: 'e'.repeat(40), runId: before },
        ],
      },
      { ...nothing, known },
    )
    expect(start.source?.known).toEqual(known)
    expect((await opening).setAside).toEqual([
      { runId: now, commit: 'd'.repeat(40) },
      { runId: before, commit: 'e'.repeat(40) },
    ])
  })

  it('ends the stream of a worker that says it set aside what it couldn’t have', async () => {
    const runId = 'war_' + 'a'.repeat(32)
    for (const setAside of [
      [{ workspaceId: '', commit: 'not a commit', runId }],
      [{ workspaceId: '', commit: 'd'.repeat(40), runId: 'not a run' }],
      [{ workspaceId: 'ws_' + '9'.repeat(32), commit: 'd'.repeat(40), runId }],
      // The same run's twice.
      [
        { workspaceId: '', commit: 'd'.repeat(40), runId },
        { workspaceId: '', commit: 'e'.repeat(40), runId },
      ],
      // More than a folder says.
      Array.from({ length: SET_ASIDE_MOST + 1 }, (_, at) => ({
        workspaceId: '',
        commit: 'd'.repeat(40),
        runId: 'war_' + at.toString(16).padStart(32, '0'),
      })),
    ]) {
      const { call, opening } = await opened(keeping, { kept: true, setAside })
      await expect(opening).rejects.toThrow()
      expect(ended(call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent invalid agent readiness.' }])
    }
    // Nor anything at all from a folder that is a run's own.
    const { call, opening } = await opened(fetching, { setAside: [{ workspaceId: '', commit: 'd'.repeat(40), runId }] })
    await expect(opening).rejects.toThrow()
    expect(ended(call)).toHaveLength(1)
  })

  it('ends the stream of a worker that says it kept a folder it wasn’t asked to open as one', async () => {
    const { pool } = home()
    const call = connect(pool, { ...keeping, capabilities })
    const opening = pool.start(workerId, { projectId, providerId: '', folderId }, { checkout: nothing })
    void opening.catch(() => undefined)
    await settle()
    send(call, { case: 'ready', value: { runId: last(call, 'start').value.runId, workspacePath: '/private/worker/w', kept: true } })
    await expect(opening).rejects.toThrow()
    expect(ended(call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent invalid agent readiness.' }])
  })
})

describe('a task’s branch pushed from its folder', () => {
  it('goes from the worker with the sign-in the workspace lends, and is what the worker says of it', async () => {
    const { call, opening } = await opened(keeping, { kept: true })
    const process = await opening
    const pushed = process.pushBranch!({ url, header: 'Authorization: Basic eDp5', commit: head, branch: 'althar/task', lease: '' })
    const asked = last(call, 'branchPush').value
    expect(asked).toMatchObject({
      workspaceId: '',
      url,
      header: 'Authorization: Basic eDp5',
      commit: head,
      branch: 'althar/task',
      leased: true,
      lease: '',
    })
    expect(asked.pushId).toMatch(/^wbp_[0-9a-f]{32}$/u)
    send(call, { case: 'branchPushed', value: { runId: asked.runId, pushId: asked.pushId, pushed: true } })
    await expect(pushed).resolves.toBeUndefined()

    // Never forced, where no lease is given; refused, in git's words.
    const refused = process.pushBranch!({ url, commit: head, branch: 'althar/task' })
    const again = last(call, 'branchPush').value
    expect(again).toMatchObject({ leased: false, header: '' })
    send(call, {
      case: 'branchPushed',
      value: { runId: again.runId, pushId: again.pushId, pushed: false, problem: '  ! [rejected] (non-fast-forward)  ' },
    })
    await expect(refused).rejects.toThrow('! [rejected] (non-fast-forward)')
    expect(ended(call)).toEqual([])
  })

  it('asks nothing it can’t, and ends the stream of a worker that answers a push not asked for', async () => {
    const { call, opening } = await opened(keeping, { kept: true })
    const process = await opening
    await expect(process.pushBranch!({ url, commit: head, branch: '--force' })).rejects.toThrow('That isn’t a branch')
    await expect(process.pushBranch!({ url: 'ext::sh', commit: head, branch: 'a' })).rejects.toThrow('That isn’t an address')
    await expect(process.pushBranch!({ url, commit: 'HEAD', branch: 'a' })).rejects.toThrow('That isn’t a commit')
    await expect(process.pushBranch!({ url, commit: head, branch: 'a', folderId: `ws_${'9'.repeat(32)}` })).rejects.toThrow(
      'This run does not own that repository.',
    )
    expect(kinds(call)).not.toContain('branchPush')
    send(call, { case: 'branchPushed', value: { runId: last(call, 'start').value.runId, pushId: `wbp_${'0'.repeat(32)}`, pushed: true } })
    expect(ended(call)).toEqual([{ code: status.FAILED_PRECONDITION, message: 'The worker said how a push went that wasn’t asked for.' }])
  })

  it('names only branches git takes as one', () => {
    for (const good of ['althar/fix-the-thing', 'main', 'feature/a.b_c-d']) expect(validBranchName(good)).toBe(true)
    for (const bad of ['', '-f', '/a', 'a/', 'a..b', 'a.lock', 'a b', 'a:b', 'a~1', 'a^', 'a@{1}', '.a', 'a/.b', 'a//b', 'a\\b'])
      expect(validBranchName(bad)).toBe(false)
  })
})

describe('the task folders a worker keeps', () => {
  it('are what the workspace names, and the worker says which others it let go', async () => {
    const { pool } = home()
    const call = connect(pool, { ...keeping, capabilities })
    const folders = [{ projectId, folderId }]
    const kept = pool.keepFolders(workerId, [projectId], folders)
    const asked = last(call, 'foldersKeep').value
    expect(asked.keepId).toMatch(/^wfk_[0-9a-f]{32}$/u)
    expect(asked.projectIds).toEqual([projectId])
    // The message names each folder by its `workspaceId`, as the worker reads it.
    expect(asked.folders).toMatchObject([{ projectId, workspaceId: folderId }])
    const gone = `ws_${'8'.repeat(32)}`
    send(call, { case: 'foldersKept', value: { keepId: asked.keepId, dropped: [{ projectId, workspaceId: gone }] } })
    await expect(kept).resolves.toEqual([{ projectId, folderId: gone }])
  })

  it('aren’t named to a worker that doesn’t keep them, and end the stream of one that answers unasked', async () => {
    const older = home()
    const call = connect(older.pool, { ...current, capabilities })
    await expect(older.pool.keepFolders(workerId, [projectId], [])).resolves.toEqual([])
    expect(kinds(call)).not.toContain('foldersKeep')
    const other = connect(home().pool, { ...keeping, capabilities })
    send(other, { case: 'foldersKept', value: { keepId: `wfk_${'0'.repeat(32)}`, dropped: [] } })
    expect(ended(other)).toEqual([{ code: status.FAILED_PRECONDITION, message: 'The worker said which task folders it let go unasked.' }])
  })
})
