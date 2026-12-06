// @vitest-environment node
import { describe, expect, it, vi } from 'vitest'

/*
 * The tunnels pages beside the conversations reach runs on workers through (workerTunnels.ts): one per run, made once,
 * kept while a page that opened it may come back to it, and a secret that goes only with what such a page itself asks
 * of it, a navigation there only where Althar or the tunnel's own document sent it.
 */

const made = vi.hoisted(() => ({ tunnels: [] as Array<{ id: string; signal: AbortSignal }> }))

vi.mock('../../../src/main/browser/workerPreview', () => ({
  previewTunnel: async (_connect: unknown, target: { id: string }, signal: AbortSignal) => {
    made.tunnels.push({ id: target.id, signal })
    const port = 40_000 + made.tunnels.length
    return { origin: `http://127.0.0.1:${port}`, host: `127.0.0.1:${port}`, secret: `secret-${made.tunnels.length}` }
  },
}))

const { workerTunnels } = await import('../../../src/main/browser/workerTunnels')

const run = (n: number) => `proc_${String(n).padStart(32, '0')}`
const PROJECT = `proj_${'b'.repeat(32)}`
const address = (n: number, path = '/') => `althar-preview://${run(n)}.${PROJECT}${path}`
const connect = () => new Promise<never>(() => {})
const TASK = 'task_1'
const OTHER = 'task_2'
const TUNNEL = 'http://127.0.0.1:40001'

/** Tunnels on a clock the test moves. */
const tunnelsAt = () => {
  let at = 0
  const tunnels = workerTunnels(connect, () => at)
  return { tunnels, later: (ms: number) => void (at += ms) }
}
const settle = () => new Promise((done) => setTimeout(done, 0))

describe('a page’s tunnel to a run on a worker', () => {
  it('is made once for a run, keeps what the window knew of it, and the page loads its own address at the path asked', async () => {
    made.tunnels.length = 0
    const { tunnels } = tunnelsAt()
    expect(tunnels.is(address(1))).toBe(true)
    expect(tunnels.is('http://localhost:5173/')).toBe(false)
    const known = { id: run(1), shown: 'hermes-box:5173', taskId: TASK, runnableId: 'run_1' }
    const first = await tunnels.reach(TASK, address(1, '/settings?tab=2'), known)
    expect(first).toBe(`${TUNNEL}/settings?tab=2`)
    expect(await tunnels.reach(OTHER, address(1))).toBe(`${TUNNEL}/`)
    expect(made.tunnels).toHaveLength(1)
    await settle()
    expect(tunnels.runOf(first)).toEqual({ ...known, projectId: PROJECT })
    expect(tunnels.runOf('http://localhost:5173/')).toBeNull()
    await expect(tunnels.reach(TASK, 'http://localhost:5173/')).rejects.toThrow()
  })

  it('adds its secret to what its own page asks of it, and to a navigation Althar or its own document sent it on', async () => {
    made.tunnels.length = 0
    const { tunnels, later } = tunnelsAt()
    await tunnels.reach(TASK, address(1))
    await settle()
    // Sent there by Althar: the navigation, and a redirect within it a moment after.
    expect(tunnels.secretFor({ url: `${TUNNEL}/`, owner: TASK, resourceType: 'mainFrame', frameUrl: null })).toBe('secret-1')
    // What a document of it asks, and a link in it followed.
    expect(tunnels.secretFor({ url: `${TUNNEL}/app.js`, owner: TASK, resourceType: 'script', frameUrl: `${TUNNEL}/` })).toBe('secret-1')
    expect(tunnels.secretFor({ url: `${TUNNEL}/next`, owner: TASK, resourceType: 'mainFrame', frameUrl: `${TUNNEL}/` })).toBe('secret-1')
    expect(tunnels.secretFor({ url: `${TUNNEL}/api`, owner: TASK, resourceType: 'xhr', referrer: `${TUNNEL}/page` })).toBe('secret-1')
    later(60_000)
    // A site elsewhere, in the same page, sending it there, or asking it, once Althar's own sending is long past.
    expect(
      tunnels.secretFor({ url: `${TUNNEL}/delete`, owner: TASK, resourceType: 'mainFrame', frameUrl: 'https://evil.example/' }),
    ).toBeNull()
    expect(tunnels.secretFor({ url: `${TUNNEL}/api`, owner: TASK, resourceType: 'xhr', frameUrl: 'https://evil.example/' })).toBeNull()
    expect(tunnels.secretFor({ url: `${TUNNEL}/api`, owner: TASK, resourceType: 'image' })).toBeNull()
    // Another owner's page, which never opened it, however it goes there.
    expect(tunnels.secretFor({ url: `${TUNNEL}/`, owner: OTHER, resourceType: 'mainFrame', frameUrl: `${TUNNEL}/` })).toBeNull()
    expect(tunnels.secretFor({ url: `${TUNNEL}/`, owner: null, resourceType: 'mainFrame' })).toBeNull()
    expect(tunnels.secretFor({ url: 'http://127.0.0.1:9/', owner: TASK, resourceType: 'mainFrame' })).toBeNull()
    // Its bar's move, typed or reload, sends it there again; to an address no tunnel of its has, nothing.
    tunnels.heading(TASK, `${TUNNEL}/settings`)
    expect(
      tunnels.secretFor({ url: `${TUNNEL}/settings`, owner: TASK, resourceType: 'mainFrame', frameUrl: 'https://evil.example/' }),
    ).toBe('secret-1')
    // Once that navigation ended, or a document in the page started one of its own, a site elsewhere sending it there
    // gets nothing, though the time Althar allows it hasn't run out.
    tunnels.settled(TASK)
    expect(
      tunnels.secretFor({ url: `${TUNNEL}/delete`, owner: TASK, resourceType: 'mainFrame', frameUrl: 'https://evil.example/' }),
    ).toBeNull()
    tunnels.heading(OTHER, `${TUNNEL}/settings`)
    expect(tunnels.secretFor({ url: `${TUNNEL}/settings`, owner: OTHER, resourceType: 'mainFrame' })).toBeNull()
  })

  it('stays however many there are while a page that opened it may come back, and closes once every one has closed', async () => {
    made.tunnels.length = 0
    const { tunnels } = tunnelsAt()
    for (let n = 1; n <= 12; n += 1) await tunnels.reach(TASK, address(n))
    await tunnels.reach(OTHER, address(1))
    await settle()
    expect(made.tunnels.every((one) => !one.signal.aborted)).toBe(true)
    tunnels.release(TASK)
    // The one another page opened too stays; the rest go.
    expect(made.tunnels[0]?.signal.aborted).toBe(false)
    expect(made.tunnels.slice(1).every((one) => one.signal.aborted)).toBe(true)
    expect(tunnels.runOf(`${TUNNEL}/`)?.id).toBe(run(1))
    tunnels.close()
    expect(made.tunnels.every((one) => one.signal.aborted)).toBe(true)
  })
})
