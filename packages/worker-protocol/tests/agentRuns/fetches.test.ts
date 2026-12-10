import { createHash } from 'node:crypto'
import { status } from '@grpc/grpc-js'
import { describe, expect, it, vi } from 'vitest'

import {
  fetchMsOf,
  MAX_REMOTE_HAVE,
  REMOTE_FETCH_MS,
  validCheckout,
  validRemoteUrl,
  type WorkerCheckout,
} from '../../src/agentRuns/agentCheckout.ts'
import { connect, current, ended, home, kinds, last, projectId, send, workerId, workspaceId } from './worker.ts'

/*
 * A worker of version 2 gets a task's code from its code host: it fetches the repository there with its own sign-in, and
 * the home's send carries only what the host hasn't, or nothing. Its check of a project asks it whether it can fetch a
 * repository, on its stream, and it answers there.
 */

const capabilities = [{ projectId, providerId: 'claude-code', folderRuns: true, keptHelpers: true }]
const url = 'https://github.com/AltharIDE/althar.git'
const head = 'a'.repeat(40)

/** Lets what is under way settle: a start finds its stream, a send its frame. */
const settle = async () => {
  for (let turn = 0; turn < 20; turn++) await Promise.resolve()
}

/** A send of nothing, the host having the task's commit: the checkout is that commit, as the worker fetches it. */
/** A worker of this release: version 2, and saying it fetches from the code host itself. */
const fetching = { ...current, fetchesFromCodeHost: true } as const

const nothing: WorkerCheckout = {
  size: 0,
  sha256: createHash('sha256').digest(),
  head,
  remote: { url, have: [head] },
  contents: async function* () {},
}

describe('a worker’s check of a repository', () => {
  it('is asked on its stream, and is what it answers: that it fetches, or git’s words', async () => {
    const { pool } = home()
    const call = connect(pool, { ...fetching, capabilities })
    const fetches = pool.checkRepository(workerId, url)
    const asked = last(call, 'repositoryCheck').value
    expect(asked.url).toBe(url)
    expect(asked.checkId).toMatch(/^wrc_[0-9a-f]{32}$/u)
    send(call, { case: 'repositoryChecked', value: { checkId: asked.checkId, fetches: true } })
    await expect(fetches).resolves.toEqual({ fetches: true })

    const refused = pool.checkRepository(workerId, url)
    const again = last(call, 'repositoryCheck').value
    send(call, {
      case: 'repositoryChecked',
      value: { checkId: again.checkId, fetches: false, problem: '  fatal: could not read Username for https://github.com  ' },
    })
    await expect(refused).resolves.toEqual({ fetches: false, problem: 'fatal: could not read Username for https://github.com' })

    // With the sign-in the home lends it, which goes with the check alone.
    const lent = pool.checkRepository(workerId, url, 'Authorization: Basic eDp5')
    const signed = last(call, 'repositoryCheck').value
    expect(signed.header).toBe('Authorization: Basic eDp5')
    send(call, { case: 'repositoryChecked', value: { checkId: signed.checkId, fetches: true } })
    await expect(lent).resolves.toEqual({ fetches: true })
    expect(asked.header).toBe('')
    await expect(pool.checkRepository(workerId, url, 'Authorization: x\r\nHost: elsewhere')).rejects.toThrow('That isn’t a sign-in')

    const unsaid = pool.checkRepository(workerId, url)
    send(call, { case: 'repositoryChecked', value: { checkId: last(call, 'repositoryCheck').value.checkId, fetches: false } })
    await expect(unsaid).resolves.toEqual({ fetches: false, problem: 'Git didn’t say why.' })
    expect(ended(call)).toEqual([])
  })

  it('isn’t asked of a worker of version 1, one not connected, or of an address a worker doesn’t fetch from', async () => {
    const older = home()
    connect(older.pool, { capabilities })
    await expect(older.pool.checkRepository(workerId, url)).rejects.toThrow('Update this worker')
    await expect(home().pool.checkRepository(workerId, url)).rejects.toThrow('The worker isn’t connected.')
    const { pool } = home()
    const call = connect(pool, { ...fetching, capabilities })
    await expect(pool.checkRepository(workerId, 'ext::sh -c touch')).rejects.toThrow('That isn’t an address a worker fetches from.')
    expect(kinds(call)).not.toContain('repositoryCheck')
  })

  it('fails where its stream ends before it answers, and ends the stream where it answers what wasn’t asked', async () => {
    const { pool } = home()
    const call = connect(pool, { ...fetching, capabilities })
    const asked = pool.checkRepository(workerId, url)
    call.emit('close')
    await expect(asked).rejects.toThrow('The worker’s connection ended before its check answered.')
    const other = connect(home().pool, { ...fetching, capabilities })
    send(other, { case: 'repositoryChecked', value: { checkId: `wrc_${'0'.repeat(32)}`, fetches: true } })
    expect(ended(other)).toEqual([
      { code: status.FAILED_PRECONDITION, message: 'The worker answered a repository check that wasn’t asked.' },
    ])
  })
})

describe('a start on a worker that fetches from the code host', () => {
  it('names the host and what the send builds on, and sends nothing where the host has it all', async () => {
    const { pool } = home()
    const call = connect(pool, { ...fetching, capabilities })
    const opening = pool.start(workerId, { projectId, providerId: '', workspaceId }, { checkout: nothing })
    void opening.catch(() => undefined)
    await settle()
    const start = last(call, 'start').value
    expect(start.source).toMatchObject({ size: 0, head, remote: { url, have: [head], header: '' } })
    send(call, { case: 'ready', value: { runId: start.runId, workspacePath: '/private/worker/workspace' } })
    await opening
    expect(kinds(call)).not.toContain('checkout')
  })

  it('waits for a fetch still under way past a send’s own time, as long as the worker gives one', async () => {
    expect(fetchMsOf([nothing, undefined, {}, nothing])).toBe(2 * REMOTE_FETCH_MS)
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      const { pool } = home()
      const call = connect(pool, { ...fetching, capabilities })
      let failed: unknown
      const opening = pool.start(workerId, { projectId, providerId: '', workspaceId }, { checkout: nothing })
      opening.catch((error: unknown) => (failed = error))
      await vi.waitFor(() => expect(kinds(call)).toContain('start'))
      // Ten minutes of a large project's first fetch, its connection's heartbeats going on meanwhile: three was all a
      // send of nothing had before.
      for (let sequence = 1; sequence <= 60; sequence++) {
        vi.advanceTimersByTime(10_000)
        send(call, { case: 'heartbeat', value: { sequence } })
      }
      await settle()
      expect(failed).toBeUndefined()
      send(call, { case: 'ready', value: { runId: last(call, 'start').value.runId, workspacePath: '/private/worker/workspace' } })
      await opening
    } finally {
      vi.useRealTimers()
    }
  })

  it('lends the worker the home’s sign-in for the fetch, with the source', async () => {
    const { pool } = home()
    const call = connect(pool, { ...fetching, capabilities })
    const lent = { ...nothing, remote: { url, have: [head], header: 'Authorization: Basic eDp5' } }
    void pool.start(workerId, { projectId, providerId: '', workspaceId }, { checkout: lent }).catch(() => undefined)
    await settle()
    expect(last(call, 'start').value.source?.remote?.header).toBe('Authorization: Basic eDp5')
  })

  it('is neither asked nor sent of a worker of version 2 that doesn’t say it fetches, as one released before it did', async () => {
    const { pool } = home()
    const call = connect(pool, { ...current, capabilities })
    expect(pool.history(workerId, projectId)?.fetches).toBeUndefined()
    await expect(pool.checkRepository(workerId, url)).rejects.toThrow('Update this worker')
    await expect(pool.start(workerId, { projectId, providerId: '', workspaceId }, { checkout: nothing })).rejects.toThrow(
      'Update this worker: it fetches a task’s code from its code host from its next release.',
    )
    expect(kinds(call)).not.toContain('repositoryCheck')
    expect(kinds(call)).not.toContain('start')
  })

  it('is refused for a worker of version 1, which takes all of it from its home', async () => {
    const { pool } = home()
    connect(pool, { capabilities: [{ projectId, providerId: 'codex' }] })
    await expect(pool.start(workerId, { projectId, providerId: 'codex', workspaceId }, { checkout: nothing })).rejects.toThrow(
      'Update this worker: it fetches a task’s code from its code host from its next release.',
    )
  })

  it('is what a worker may take: nothing only with a host, and only from an address it fetches from', () => {
    expect(validCheckout(nothing)).toBe(true)
    const { remote: _, ...alone } = nothing
    expect(validCheckout(alone)).toBe(false)
    expect(validCheckout({ ...nothing, remote: { url: '--upload-pack=x', have: [head] } })).toBe(false)
    expect(validCheckout({ ...nothing, remote: { url, have: ['not a commit'] } })).toBe(false)
    expect(validCheckout({ ...nothing, remote: { url, have: [head], header: 'Authorization: Bearer t' } })).toBe(true)
    for (const header of ['Authorization: x\nHost: y', 'no colon', 'Bad Name: x', `Authorization: ${'a'.repeat(9000)}`])
      expect(validCheckout({ ...nothing, remote: { url, have: [head], header } })).toBe(false)
    expect(validCheckout({ ...nothing, remote: { url, have: Array.from({ length: MAX_REMOTE_HAVE + 1 }, () => head) } })).toBe(false)
    for (const good of [url, 'git@github.com:AltharIDE/althar.git', 'ssh://git@host/a.git', 'file:///srv/a'])
      expect(validRemoteUrl(good)).toBe(true)
    for (const bad of ['', 'http://github.com/a', 'https://github.com/a b', 'ext::sh', '/srv/a', 'https://x@/a'])
      expect(validRemoteUrl(bad)).toBe(false)
  })
})
