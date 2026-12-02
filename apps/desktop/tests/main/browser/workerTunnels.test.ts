// @vitest-environment node
import { describe, expect, it, vi } from 'vitest'

/*
 * The tunnels pages beside the conversations reach runs on workers through (workerTunnels.ts): one per run, made once,
 * and a secret that goes only with what the page itself asks of its tunnel.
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
const address = (n: number, path = '/') => `althar-preview://${run(n)}.proj_${'b'.repeat(32)}${path}`
const connect = () => new Promise<never>(() => {})

describe('a page’s tunnel to a run on a worker', () => {
  it('is made once for a run, and the page loads its own address, at the path asked for', async () => {
    made.tunnels.length = 0
    const tunnels = workerTunnels(connect)
    expect(tunnels.is(address(1))).toBe(true)
    expect(tunnels.is('http://localhost:5173/')).toBe(false)
    const first = await tunnels.reach(address(1, '/settings?tab=2'))
    expect(first).toBe('http://127.0.0.1:40001/settings?tab=2')
    expect(await tunnels.reach(address(1))).toBe('http://127.0.0.1:40001/')
    expect(made.tunnels).toHaveLength(1)
    // The window says what it shows by the run.
    expect(tunnels.runOf(first)).toBe(run(1))
    expect(tunnels.runOf('http://localhost:5173/')).toBeNull()
    await expect(tunnels.reach('http://localhost:5173/')).rejects.toThrow()
  })

  it('adds its secret only to what the page itself asks of it', async () => {
    made.tunnels.length = 0
    const tunnels = workerTunnels(connect)
    await tunnels.reach(address(1))
    await Promise.resolve()
    const tunnel = 'http://127.0.0.1:40001'
    // The page going there, and what a document of it asks.
    expect(tunnels.secretFor({ url: `${tunnel}/`, resourceType: 'mainFrame' })).toBe('secret-1')
    expect(tunnels.secretFor({ url: `${tunnel}/app.js`, resourceType: 'script', frameUrl: `${tunnel}/` })).toBe('secret-1')
    expect(tunnels.secretFor({ url: `${tunnel}/api`, resourceType: 'xhr', frameUrl: null, referrer: `${tunnel}/page` })).toBe('secret-1')
    // A site elsewhere that asks it gets nothing added; nor does an address no tunnel has.
    expect(tunnels.secretFor({ url: `${tunnel}/api`, resourceType: 'xhr', frameUrl: 'https://example.com/' })).toBeNull()
    expect(tunnels.secretFor({ url: `${tunnel}/api`, resourceType: 'image' })).toBeNull()
    expect(tunnels.secretFor({ url: 'http://127.0.0.1:9/', resourceType: 'mainFrame' })).toBeNull()
  })

  it('keeps a few at once, the oldest going first, and closes them all as Althar quits', async () => {
    made.tunnels.length = 0
    const tunnels = workerTunnels(connect)
    for (let n = 1; n <= 9; n += 1) await tunnels.reach(address(n))
    expect(made.tunnels[0]?.signal.aborted).toBe(true)
    expect(made.tunnels.slice(1).every((one) => !one.signal.aborted)).toBe(true)
    // The oldest's page says it isn't on a tunnel any more; opened again, it is made again.
    expect(tunnels.runOf('http://127.0.0.1:40001/')).toBeNull()
    await tunnels.reach(address(1))
    expect(made.tunnels).toHaveLength(10)
    tunnels.close()
    expect(made.tunnels.every((one) => one.signal.aborted)).toBe(true)
  })
})
