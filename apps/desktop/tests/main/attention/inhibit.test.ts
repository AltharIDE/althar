// @vitest-environment node
import { describe, expect, it, vi } from 'vitest'

import { holdThroughPortal } from '../../../src/main/attention/inhibit'
import type { Call, Heard, SessionBus } from '../../../src/main/system/sessionBus'

/*
 * This computer held awake in a Flatpak, through the desktop's Inhibit
 * portal (DEV-112): a hold is a connection of its own, which asks the portal
 * to hold the session from suspending, listens for the portal failing it, and
 * closes the request and the connection as it lets go. Whatever stops it
 * holding, it says, once.
 */

/** The session's bus as the portal answers on it: `inhibit` is its answer to Inhibit, the request's path by default. */
const sessionBus = (inhibit?: (call: Call) => Promise<string | number | undefined>) => {
  const calls: Array<Call> = []
  const sent: Array<Call> = []
  const listeners: Array<(signal: Heard) => void> = []
  let end = () => undefined as void
  const closed = new Promise<void>((resolve) => {
    end = resolve
  })
  const bus: SessionBus = {
    name: ':1.42',
    call: vi.fn(async (call: Call) => {
      calls.push(call)
      if (call.member !== 'Inhibit') return undefined
      if (inhibit !== undefined) return inhibit(call)
      const options = call.body?.[2]
      const token = options?.[0] === 'a{sv}' ? options[1].handle_token : ''
      return `/org/freedesktop/portal/desktop/request/1_42/${token}`
    }),
    post: vi.fn((call: Call) => void sent.push(call)),
    signals: (listener) => void listeners.push(listener),
    closed,
    close: vi.fn(() => end()),
  }
  return {
    bus,
    calls,
    sent,
    /** A signal the bus routes here. */
    signal: (signal: Heard) => listeners.forEach((listener) => listener(signal)),
    /** The bus ends the connection. */
    drop: () => end(),
  }
}

const hold = (connect: () => Promise<SessionBus>) => holdThroughPortal({ connect, reason: () => 'Work is running' })

const requestOf = (calls: ReadonlyArray<Call>) => {
  const options = calls.find((call) => call.member === 'Inhibit')?.body?.[2]
  return `/org/freedesktop/portal/desktop/request/1_42/${options?.[0] === 'a{sv}' ? options[1].handle_token : ''}`
}

describe('keeping this computer awake through the Inhibit portal', () => {
  it('asks the portal to hold the session from suspending, with why, listening for its answer first; holds once it answers', async () => {
    const { bus, calls } = sessionBus()
    const said = vi.fn()
    hold(async () => bus)(said)
    await vi.waitFor(() => expect(said).toHaveBeenCalledWith(true))
    const [match, inhibit] = calls
    expect(match?.member).toBe('AddMatch')
    expect(inhibit).toMatchObject({
      destination: 'org.freedesktop.portal.Desktop',
      path: '/org/freedesktop/portal/desktop',
      interface: 'org.freedesktop.portal.Inhibit',
      member: 'Inhibit',
    })
    expect(inhibit?.body?.slice(0, 2)).toEqual([
      ['s', ''],
      ['u', 4],
    ])
    const options = inhibit?.body?.[2]
    expect(options?.[0]).toBe('a{sv}')
    const { handle_token: token, reason } = options?.[0] === 'a{sv}' ? options[1] : {}
    expect(reason).toBe('Work is running')
    expect(token).toMatch(/^althar_[0-9a-f]{16}$/)
    // The request's path, as the portal makes it from this connection's name and the token.
    expect(match?.body).toEqual([
      [
        's',
        `type='signal',sender='org.freedesktop.portal.Desktop',interface='org.freedesktop.portal.Request',member='Response',path='/org/freedesktop/portal/desktop/request/1_42/${token}'`,
      ],
    ])
    expect(said).toHaveBeenCalledOnce()
  })

  it('let go, closes the request and then the connection, and says nothing more', async () => {
    const { bus, calls, sent, drop } = sessionBus()
    const said = vi.fn()
    const letGo = hold(async () => bus)(said)
    await vi.waitFor(() => expect(said).toHaveBeenCalledWith(true))
    letGo()
    expect(sent).toEqual([
      {
        destination: 'org.freedesktop.portal.Desktop',
        path: requestOf(calls),
        interface: 'org.freedesktop.portal.Request',
        member: 'Close',
      },
    ])
    expect(bus.close).toHaveBeenCalledOnce()
    drop()
    letGo()
    await bus.closed
    expect(said).toHaveBeenCalledOnce()
    expect(bus.close).toHaveBeenCalledOnce()
  })

  it('is refused where the portal can’t be reached, and closes the connection', async () => {
    const { bus } = sessionBus(async () => {
      throw new Error('org.freedesktop.DBus.Error.ServiceUnknown: The name is not activatable')
    })
    const said = vi.fn()
    hold(async () => bus)(said)
    await vi.waitFor(() =>
      expect(said).toHaveBeenCalledExactlyOnceWith(false, 'org.freedesktop.DBus.Error.ServiceUnknown: The name is not activatable'),
    )
    expect(bus.close).toHaveBeenCalledOnce()
  })

  it('is refused where there is no session bus', async () => {
    const said = vi.fn()
    hold(() => Promise.reject(new Error('No session bus to connect to')))(said)
    await vi.waitFor(() => expect(said).toHaveBeenCalledExactlyOnceWith(false, 'No session bus to connect to'))
  })

  it('is refused where the desktop fails the hold after the portal took it, hearing only its own request’s answer', async () => {
    const { bus, calls, signal } = sessionBus()
    const said = vi.fn()
    hold(async () => bus)(said)
    await vi.waitFor(() => expect(said).toHaveBeenCalledWith(true))
    const response = { kind: 'signal', serial: 9, interface: 'org.freedesktop.portal.Request', member: 'Response' } as const
    // Another request's answer, and one that holds, change nothing.
    signal({ ...response, path: '/org/freedesktop/portal/desktop/request/1_42/other', first: 2 })
    signal({ ...response, path: requestOf(calls), first: 0 })
    expect(said).toHaveBeenCalledOnce()
    signal({ ...response, path: requestOf(calls), first: 2 })
    expect(said).toHaveBeenLastCalledWith(false, 'The desktop refused to hold it awake (2)')
    expect(bus.close).toHaveBeenCalledOnce()
  })

  it('is refused where the connection ends while it holds', async () => {
    const { bus, drop } = sessionBus()
    const said = vi.fn()
    hold(async () => bus)(said)
    await vi.waitFor(() => expect(said).toHaveBeenCalledWith(true))
    drop()
    await vi.waitFor(() => expect(said).toHaveBeenLastCalledWith(false, 'The session bus closed the connection'))
    expect(said).toHaveBeenCalledTimes(2)
  })

  it('let go before it connects, closes the connection as it comes and asks the portal nothing', async () => {
    const { bus, calls } = sessionBus()
    let connected = (_bus: SessionBus) => undefined as void
    const said = vi.fn()
    const letGo = hold(() => new Promise((resolve) => (connected = resolve)))(said)
    letGo()
    connected(bus)
    await vi.waitFor(() => expect(bus.close).toHaveBeenCalledOnce())
    expect(calls).toEqual([])
    expect(said).not.toHaveBeenCalled()
  })
})
