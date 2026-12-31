import { createServer, type Server } from 'node:http'
import type { AddressInfo } from 'node:net'

import { callbackOf } from '@althar/provider-adapters/signInCallback'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { listenForSignIn } from '../../../src/main/workspaces/signInListener'
import { signInActionOf, signInRelay } from '../../../src/main/workspaces/signInRelay'
import type { WorkerSignInEvent } from '../../../src/workspaces/workers'

/* This computer's end of a sign-in on a worker whose page sends the browser back to the agent's own loopback there. */

const ending: Array<() => void> = []
afterEach(() => {
  for (const end of ending.splice(0)) end()
})
const listening = (port = 0) =>
  new Promise<{ server: Server; port: number }>((resolve) => {
    const server = createServer((_request, response) => response.end('another program'))
    server.listen(port, '127.0.0.1', () => resolve({ server, port: (server.address() as AddressInfo).port }))
  })
/** A port nothing listens on now. */
const freePort = async () => {
  const { server, port } = await listening()
  await new Promise((done) => server.close(done))
  return port
}
const linkTo = (port: number) => `https://accounts.test/auth?state=s1&redirect_uri=${encodeURIComponent(`http://127.0.0.1:${port}/`)}`
const refused = (port: number) => expect(fetch(`http://127.0.0.1:${port}/?state=s1`)).rejects.toThrow('fetch failed')

const relayed = (listen?: typeof listenForSignIn) => {
  const said: WorkerSignInEvent[] = []
  const sent: unknown[] = []
  const stop = vi.fn()
  const relay = signInRelay({ say: (event) => said.push(event), send: (message) => sent.push(message), stop, ...(listen && { listen }) })
  ending.push(relay.close)
  return { relay, said, sent, stop }
}
const opened = async (more: { readonly port?: number } = {}) => {
  const port = more.port ?? (await freePort())
  const link = linkTo(port)
  const all = relayed()
  all.relay.hear({ kind: 'open', url: link, callback: true })
  all.relay.hear({ kind: 'browser', link, paste: false, callback: true })
  // Nothing opens before this computer listens.
  expect(all.said).toEqual([])
  await vi.waitFor(() => expect(all.said).toHaveLength(2))
  return { ...all, port, link }
}

describe('the browser’s way back', () => {
  it('goes to the worker once, and the browser is shown the agent’s own page, with nothing in it run', async () => {
    const { relay, said, sent, port, link } = await opened()
    expect(said).toEqual([
      { kind: 'open', url: link },
      { kind: 'browser', link, paste: false },
    ])
    const page = fetch(`http://127.0.0.1:${port}/?state=s1&code=x`)
    await vi.waitFor(() => expect(sent).toEqual([{ callback: '/?state=s1&code=x' }]))
    await refused(port)
    relay.hear({ kind: 'called-back', status: 200, page: '<h1>Signed in</h1>' })
    const answered = await page
    expect(await answered.text()).toBe('<h1>Signed in</h1>')
    expect(answered.headers.get('content-security-policy')).toContain('sandbox')
    relay.hear({ kind: 'done', who: null, plan: null })
    relay.hear({ kind: 'agents', agents: [] })
    expect(said.slice(2).map((one) => one.kind)).toEqual(['done', 'agents'])
    expect(sent).toHaveLength(1)
  })

  it('turns away another state, path or method, which the worker never hears of, and goes on waiting', async () => {
    const { sent, port } = await opened()
    const at = `http://127.0.0.1:${port}`
    const answers = await Promise.all([
      fetch(`${at}/?state=s2&code=x`),
      fetch(`${at}/favicon.ico`),
      fetch(`${at}/other?state=s1&code=x`),
      fetch(`${at}/?state=s1&code=x`, { method: 'POST' }),
    ])
    expect(answers.map((one) => one.status)).toEqual([404, 404, 404, 404])
    expect(await answers[0]!.text()).toContain('Nothing here')
    expect(sent).toEqual([])
    void fetch(`${at}/?state=s1&code=x`).catch(() => undefined)
    await vi.waitFor(() => expect(sent).toHaveLength(1))
  })

  it('sends the browser back to Althar where the agent gave no page, or the sign-in ended first', async () => {
    for (const end of [
      { kind: 'called-back', status: 302 },
      { kind: 'called-back', status: 'x' },
      { kind: 'failed', message: 'Not approved.' },
    ] as const) {
      const { relay, sent, port } = await opened()
      const page = fetch(`http://127.0.0.1:${port}/?state=s1&code=x`)
      await vi.waitFor(() => expect(sent).toHaveLength(1))
      relay.hear(end)
      const answered = await page
      expect(answered.status).toBe(200)
      expect(await answered.text()).toContain('Back to Althar')
    }
  })

  it('stops listening once done, failed, cancelled, cut off or out of time', async () => {
    for (const end of ['done', 'failed', 'close', 'end'] as const) {
      const { relay, said, port } = await opened()
      if (end === 'done') relay.hear({ kind: 'done', who: null, plan: null })
      else if (end === 'failed') relay.hear({ kind: 'failed', message: 'Not finished in time.' })
      else relay[end]()
      await refused(port)
      // Stopped here, nothing more is said; cut off, what the worker said last still is.
      const before = said.length
      relay.hear({ kind: 'agents', agents: [] })
      expect(said).toHaveLength(end === 'close' ? before : before + 1)
    }
    const port = await freePort()
    expect(await listenForSignIn(callbackOf(linkTo(port))!, vi.fn(), 20)).not.toBeNull()
    await vi.waitFor(() => refused(port))
  })

  it('leaves no listener behind where the sign-in ends while the port is being taken', async () => {
    for (const end of ['close', 'failed'] as const) {
      const close = vi.fn()
      let give: (listener: { answer: () => void; close: () => void }) => void = () => {}
      const { relay, said } = relayed(() => new Promise((resolve) => (give = resolve)))
      relay.hear({ kind: 'open', url: linkTo(54761), callback: true })
      if (end === 'close') relay.close()
      else relay.hear({ kind: 'failed', message: 'It stopped.' })
      give({ answer: vi.fn(), close })
      await vi.waitFor(() => expect(close).toHaveBeenCalled())
      // Its page never opens.
      expect(said.map((one) => one.kind)).toEqual(end === 'close' ? [] : ['failed'])
    }
  })

  it('asks for the address the browser ended on where the port is taken here, and takes this sign-in’s alone', async () => {
    const other = await listening()
    ending.push(() => other.server.close())
    const { relay, said, sent, link } = await opened({ port: other.port })
    const asking = { kind: 'browser', link, paste: true, address: true }
    expect(said).toEqual([{ kind: 'open', url: link }, asking])
    relay.paste(`http://127.0.0.1:${other.port}/?state=s2&code=x`)
    relay.paste('4/0abc')
    // Far too long: refused as any other, and the sign-in goes on.
    relay.paste('x'.repeat(5_000))
    expect(sent).toEqual([])
    expect(said.slice(2).map((one) => one.kind)).toEqual(['refused', 'refused', 'refused'])
    relay.paste(`http://127.0.0.1:${other.port}/?state=s1&code=x`)
    relay.paste(`http://127.0.0.1:${other.port}/?state=s1&code=x`)
    expect(sent).toEqual([{ callback: '/?state=s1&code=x' }])
    expect(said[5]).toEqual(asking)
  })

  it('says an older worker needs its update, stops it, and never opens the page', () => {
    const { relay, said, stop } = relayed()
    const link = linkTo(54761)
    relay.hear({ kind: 'open', url: link })
    relay.hear({ kind: 'browser', link, paste: false })
    relay.hear({ kind: 'agents', agents: [] })
    expect(said).toEqual([
      { kind: 'failed', message: 'This worker’s release can’t finish this sign-in. Update the worker, then sign in again.' },
    ])
    expect(stop).toHaveBeenCalledOnce()
  })

  it('passes every other sign-in as it is, its code pasted back too', () => {
    const { relay, said, sent } = relayed()
    const events: WorkerSignInEvent[] = [
      { kind: 'browser', link: null, paste: false },
      { kind: 'browser', link: 'https://claude.com/cai/oauth/authorize?code=true&state=s1', paste: true },
      { kind: 'refused', message: 'Invalid code.' },
    ]
    for (const event of events) relay.hear(event)
    relay.paste('CODE#1')
    expect(said).toEqual(events)
    // Far too long to be a code: said, and never sent.
    relay.paste('x'.repeat(5_000))
    expect(sent).toEqual([{ paste: 'CODE#1' }])
    expect(said.at(-1)).toEqual({ kind: 'refused', message: 'That isn’t the code the page shows. Copy just the code.' })
  })

  it('cancels only where the window says to, never for a paste of any length', () => {
    const long = 'x'.repeat(5_000)
    expect(signInActionOf({ paste: long })).toEqual({ paste: long })
    expect(signInActionOf({ cancel: true })).toEqual({ cancel: true })
    for (const other of [{ paste: 1 }, { cancel: false }, {}, null, 'cancel']) expect(signInActionOf(other)).toBeNull()
  })
})
