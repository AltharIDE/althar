// @vitest-environment node
import { mkdtempSync } from 'node:fs'
import { createServer, type Server, type Socket } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  connectSessionBus,
  encodeMessage,
  type Heard,
  type Message,
  messageLength,
  readMessage,
  type SessionBus,
  socketOf,
} from '../../../src/main/system/sessionBus'

/*
 * Main's own connection to the session's D-Bus (DEV-112), for the Inhibit
 * portal: it signs in as this user, says Hello, calls and hears answers and
 * signals, and ends. Its wire format is held to GDBus's: messages GDBus wrote
 * (Gio.DBusMessage.to_blob) read as GDBus meant them, and the Inhibit call it
 * writes is the bytes GDBus reads back as that call (Gio.DBusMessage.new_from_blob).
 */

const PORTAL = { destination: 'org.freedesktop.portal.Desktop', path: '/org/freedesktop/portal/desktop' }
const REQUEST = '/org/freedesktop/portal/desktop/request/1_42/althar_t'

/** GDBus's: the portal's return of the request (and big-endian), a bus's error, and the portal's Response signal. */
const GDBUS = {
  return:
    '6c0201013a000000070000003000000007017300040000003a312e370000000006017300050000003a312e343200000008016700016f00000501750003000000350000002f6f72672f667265656465736b746f702f706f7274616c2f6465736b746f702f726571756573742f315f34322f616c746861725f7400',
  returnBig:
    '420201010000003a000000070000003007017300000000043a312e370000000006017300000000053a312e343200000008016700016f00000501750000000003000000352f6f72672f667265656465736b746f702f706f7274616c2f6465736b746f702f726571756573742f315f34322f616c746861725f7400',
  error:
    '6c03010120000000080000006800000007017300140000006f72672e667265656465736b746f702e444275730000000004017300290000006f72672e667265656465736b746f702e444275732e4572726f722e53657276696365556e6b6e6f776e00000000000000080167000173000005017500030000001b000000546865206e616d65206973206e6f74206163746976617461626c6500',
  signal:
    '6c04010108000000090000009900000007017300040000003a312e370000000001016f00350000002f6f72672f667265656465736b746f702f706f7274616c2f6465736b746f702f726571756573742f315f34322f616c746861725f74000000020173001e0000006f72672e667265656465736b746f702e706f7274616c2e526571756573740000080167000675617b73767d00000000000301730008000000526573706f6e736500000000000000000200000000000000',
}

/** The Inhibit call as this writes it, which GDBus reads as `('', uint32 4, {'handle_token': <'althar_t'>, 'reason': <'Work is running'>})`. */
const INHIBIT =
  '6c0100015c000000030000009500000001016f001f0000002f6f72672f667265656465736b746f702f706f7274616c2f6465736b746f7000060173001e0000006f72672e667265656465736b746f702e706f7274616c2e4465736b746f700000020173001e0000006f72672e667265656465736b746f702e706f7274616c2e496e686962697400000301730007000000496e68696269740008016700077375617b73767d000000000000000000000000040000004c0000000c00000068616e646c655f746f6b656e0001730008000000616c746861725f74000000000000000006000000726561736f6e0001730000000f000000576f726b2069732072756e6e696e6700'

describe('the session bus’s wire format', () => {
  it('writes the Inhibit call as GDBus reads it', () => {
    const call = encodeMessage({
      kind: 'call',
      serial: 3,
      ...PORTAL,
      interface: 'org.freedesktop.portal.Inhibit',
      member: 'Inhibit',
      body: [
        ['s', ''],
        ['u', 4],
        ['a{sv}', { handle_token: 'althar_t', reason: 'Work is running' }],
      ],
    })
    expect(call.toString('hex')).toBe(INHIBIT)
    expect(messageLength(call)).toBe(call.length)
    expect(readMessage(call)).toEqual({
      kind: 'call',
      serial: 3,
      path: PORTAL.path,
      interface: 'org.freedesktop.portal.Inhibit',
      member: 'Inhibit',
      first: '',
    })
  })

  it('reads what GDBus writes: a return, either way round, an error and a signal', () => {
    const read = (hex: string) => readMessage(Buffer.from(hex, 'hex'))
    expect(read(GDBUS.return)).toEqual({ kind: 'return', serial: 7, replyTo: 3, first: REQUEST })
    expect(read(GDBUS.returnBig)).toEqual(read(GDBUS.return))
    expect(read(GDBUS.error)).toEqual({
      kind: 'error',
      serial: 8,
      replyTo: 3,
      error: 'org.freedesktop.DBus.Error.ServiceUnknown',
      first: 'The name is not activatable',
    })
    expect(read(GDBUS.signal)).toEqual({
      kind: 'signal',
      serial: 9,
      path: REQUEST,
      interface: 'org.freedesktop.portal.Request',
      member: 'Response',
      first: 2,
    })
    for (const hex of Object.values(GDBUS)) expect(messageLength(Buffer.from(hex, 'hex'))).toBe(hex.length / 2)
  })

  it('waits for a message’s start before saying its length, and refuses what isn’t one', () => {
    expect(messageLength(Buffer.from(GDBUS.return, 'hex').subarray(0, 15))).toBeUndefined()
    expect(() => messageLength(Buffer.from('HTTP/1.1 400 Bad Request\r\n'))).toThrow('Not a D-Bus message')
    // A length far past any answer to what this asks is a bus gone wrong.
    expect(() => messageLength(Buffer.from('6c020101ffffff0f0700000030000000', 'hex'))).toThrow(/bytes/)
  })

  it('finds the socket an address names: a path, an abstract one, escaped, the first of several that is one', () => {
    expect(socketOf('unix:path=/run/flatpak/bus')).toBe('/run/flatpak/bus')
    expect(socketOf('unix:abstract=/tmp/dbus-AbCd,guid=0123')).toBe('\0/tmp/dbus-AbCd')
    expect(socketOf('unix:path=/run/user/1000/my%20bus')).toBe('/run/user/1000/my bus')
    expect(socketOf('tcp:host=localhost,port=4000;unix:path=/run/user/1000/bus')).toBe('/run/user/1000/bus')
    expect(socketOf('tcp:host=localhost,port=4000')).toBeUndefined()
    expect(socketOf('')).toBeUndefined()
    expect(socketOf(undefined)).toBeUndefined()
  })
})

/*
 * What the tests opened, ended after each, whether it passed or not: the bus's end of each connection first, so the
 * connection closes on both ends and no server waits on one to drain; then each connection of main's own, and each bus.
 */
const servers: Array<Server> = []
const accepted = new Set<Socket>()
const buses: Array<SessionBus> = []
afterEach(async () => {
  for (const socket of accepted) socket.destroy()
  accepted.clear()
  for (const bus of buses.splice(0)) bus.close()
  await Promise.all(servers.splice(0).map((server) => new Promise((resolve) => server.close(resolve))))
})

/** Main's connection to the test's bus, ended after the test. */
const connected = async (address: string) => {
  const bus = await connectSessionBus(address, 1000)
  buses.push(bus)
  return bus
}

/**
 * A session bus of the test's own, on a socket in a fresh folder: it signs in whoever says who they are, or refuses
 * them, answers Hello with `:1.42`, and hands each later message to `heard`, with a way to answer on that connection.
 */
const startBus = async (heard: (message: Heard, reply: (message: Message) => void, socket: Socket) => void, refuse = false) => {
  const signedIn: Array<string> = []
  const server = createServer((socket) => {
    accepted.add(socket)
    socket.on('close', () => accepted.delete(socket))
    let pending = Buffer.alloc(0)
    // Its sign-in, then BEGIN, then messages.
    let state: 'auth' | 'begin' | 'messages' = 'auth'
    let serial = 100
    const reply = (message: Message) => socket.write(encodeMessage(message))
    socket.on('data', (chunk) => {
      pending = Buffer.concat([pending, chunk])
      for (let line = pending.indexOf('\r\n'); state !== 'messages' && line !== -1; line = pending.indexOf('\r\n')) {
        const said = pending.toString('ascii', 0, line)
        pending = pending.subarray(line + 2)
        if (state === 'begin') {
          expect(said).toBe('BEGIN')
          state = 'messages'
          break
        }
        signedIn.push(said)
        if (refuse) return void socket.end('REJECTED EXTERNAL\r\n')
        socket.write('OK 0123456789abcdef0123456789abcdef\r\n')
        state = 'begin'
      }
      if (state !== 'messages') return
      for (let length = messageLength(pending); length !== undefined && pending.length >= length; length = messageLength(pending)) {
        const message = readMessage(pending.subarray(0, length))
        pending = pending.subarray(length)
        serial += 1
        if (message.member === 'Hello') reply({ kind: 'return', serial, replyTo: message.serial, body: [['s', ':1.42']] })
        else heard(message, (answer) => reply({ ...answer, serial }), socket)
      }
    })
  })
  servers.push(server)
  const path = join(mkdtempSync(join(tmpdir(), 'althar-bus-')), 'bus')
  // A socket that can't be listened on fails the test now, rather than leaving it to wait out its time.
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject)
    server.listen(path, () => {
      server.off('error', reject)
      resolve()
    })
  })
  return { address: `unix:path=${path}`, signedIn }
}

/*
 * Only where a session bus is a unix socket. Main connects to one only in a Flatpak (main.ts: on Linux, with
 * FLATPAK_ID), so never on Windows, where Node listens on a path only as a named pipe (`\\.\pipe\…`) and refuses a
 * folder's.
 */
describe.runIf(process.platform !== 'win32')('a connection of main’s own to the session bus', () => {
  it('signs in as this user, says Hello first, and is called by the name the bus gave it', async () => {
    const heard = vi.fn()
    const { address, signedIn } = await startBus(heard)
    const bus = await connected(address)
    expect(signedIn).toEqual([`\0AUTH EXTERNAL ${Buffer.from('1000').toString('hex')}`])
    expect(bus.name).toBe(':1.42')
    expect(heard).not.toHaveBeenCalled()
    bus.close()
    await bus.closed
  })

  it('calls, with what the call returns first, or its error’s name and message', async () => {
    const { address } = await startBus((message, reply) => {
      if (message.member === 'Inhibit') reply({ kind: 'return', replyTo: message.serial, serial: 0, body: [['o', REQUEST]] })
      else
        reply({
          kind: 'error',
          replyTo: message.serial,
          serial: 0,
          error: 'org.freedesktop.DBus.Error.UnknownMethod',
          body: [['s', 'No such method']],
        })
    })
    const bus = await connected(address)
    const inhibit = { ...PORTAL, interface: 'org.freedesktop.portal.Inhibit' }
    await expect(bus.call({ ...inhibit, member: 'Inhibit', body: [['s', '']] })).resolves.toBe(REQUEST)
    await expect(bus.call({ ...inhibit, member: 'Nothing' })).rejects.toThrow('org.freedesktop.DBus.Error.UnknownMethod: No such method')
    bus.close()
  })

  it('hears the signals routed to it, and what comes in pieces or together', async () => {
    const { address } = await startBus((message, _reply, socket) => {
      const signal = encodeMessage({
        kind: 'signal',
        serial: 7,
        path: REQUEST,
        interface: 'org.freedesktop.portal.Request',
        member: 'Response',
        body: [
          ['u', 2],
          ['a{sv}', {}],
        ],
      })
      const answer = encodeMessage({ kind: 'return', serial: 8, replyTo: message.serial })
      // The signal and the first half of the answer at once, then the rest.
      const both = Buffer.concat([signal, answer])
      socket.write(both.subarray(0, signal.length + 10))
      setImmediate(() => socket.write(both.subarray(signal.length + 10)))
    })
    const bus = await connected(address)
    const signals = vi.fn()
    bus.signals(signals)
    await expect(bus.call({ ...PORTAL, interface: 'org.freedesktop.DBus', member: 'AddMatch' })).resolves.toBeUndefined()
    expect(signals).toHaveBeenCalledExactlyOnceWith({
      kind: 'signal',
      serial: 7,
      path: REQUEST,
      interface: 'org.freedesktop.portal.Request',
      member: 'Response',
      first: 2,
    })
    bus.close()
  })

  it('posts what it waits for no answer to, and ends, once what it sent is written', async () => {
    const heard: Array<Heard> = []
    let ended = () => undefined as void
    const end = new Promise<void>((resolve) => (ended = resolve))
    const { address } = await startBus((message, _reply, socket) => {
      heard.push(message)
      socket.on('end', ended)
    })
    const bus = await connected(address)
    bus.post({ ...PORTAL, path: REQUEST, interface: 'org.freedesktop.portal.Request', member: 'Close' })
    bus.close()
    await end
    await bus.closed
    expect(heard.map((one) => [one.path, one.member])).toEqual([[REQUEST, 'Close']])
  })

  it('settles as the bus ends the connection, failing a call still waiting', async () => {
    const { address } = await startBus((_message, _reply, socket) => socket.end())
    const bus = await connected(address)
    await expect(bus.call({ ...PORTAL, interface: 'org.freedesktop.portal.Inhibit', member: 'Inhibit' })).rejects.toThrow(
      'The session bus connection closed',
    )
    await bus.closed
    await expect(bus.call({ ...PORTAL, interface: 'org.freedesktop.portal.Inhibit', member: 'Inhibit' })).rejects.toThrow()
  })

  it('fails where there is no bus, or it won’t sign this user in', async () => {
    await expect(connectSessionBus(undefined, 1000)).rejects.toThrow('No session bus to connect to')
    await expect(connectSessionBus(`unix:path=${join(mkdtempSync(join(tmpdir(), 'althar-bus-')), 'none')}`, 1000)).rejects.toThrow(/ENOENT/)
    const { address } = await startBus(vi.fn(), true)
    await expect(connectSessionBus(address, 1000)).rejects.toThrow('The session bus said REJECTED EXTERNAL')
  })
})
