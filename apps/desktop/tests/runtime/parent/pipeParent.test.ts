// @vitest-environment node
import { closeSync, mkdtempSync, openSync, rmSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { duplexPair, type Duplex } from 'node:stream'

import { decodeWire, encodeWire } from '@althar/contracts'
import { MAX_SOCKET_FRAME } from '@althar/transport-node'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { channelsOver } from '../../../src/runtime/parent/channels'
import type { Hearing, ParentClient } from '../../../src/runtime/parent/parent'
import { pipeHere, pipeOn, pipeParent } from '../../../src/runtime/parent/pipeParent'

/*
 * The native app as the runtime's parent: one pipe between them, carrying the control channel and every window's
 * connection, each frame under its connection's number. No window reaches the runtime any other way.
 */

/** A frame on the pipe: the connection's number and the body's length, four bytes each, big-endian, then the wire's JSON. */
const frame = (c: number, message: unknown) => {
  const body = Buffer.from(encodeWire(message))
  const header = Buffer.alloc(8)
  header.writeUInt32BE(c, 0)
  header.writeUInt32BE(body.length, 4)
  return Buffer.concat([header, body])
}

/** Every whole frame in what came over the pipe: whose, and the message. */
const framesIn = (bytes: Buffer) => {
  const frames: Array<{ readonly c: number; readonly m: unknown }> = []
  for (let at = 0; at + 8 <= bytes.length;) {
    const length = bytes.readUInt32BE(at + 4)
    if (at + 8 + length > bytes.length) break
    frames.push({ c: bytes.readUInt32BE(at), m: decodeWire(bytes.subarray(at + 8, at + 8 + length).toString('utf8')) })
    at += 8 + length
  }
  return frames
}

const until = async (done: () => boolean, what: string) => {
  const by = Date.now() + 5_000
  while (!done()) {
    if (Date.now() > by) throw new Error(`Waited for ${what}`)
    await new Promise((resolve) => setTimeout(resolve, 5))
  }
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 20))

const opened: Array<() => void> = []
afterEach(() => {
  for (const end of opened.splice(0)) end()
})

/** The runtime's end of the pipe, with its parent; the app's end as raw bytes, and what the runtime heard of it. */
const pipe = ({ listening = true } = {}) => {
  const [runtimeEnd, appEnd]: [Duplex, Duplex] = duplexPair()
  const unframed: Array<unknown> = []
  const parent = pipeParent(channelsOver({ readable: runtimeEnd, writable: runtimeEnd }, (message) => void unframed.push(message)))
  const said: Array<unknown> = []
  const clients: Array<ParentClient> = []
  const hearing: Hearing = { said: (message) => void said.push(message), client: (client) => void clients.push(client) }
  if (listening) parent.listen(hearing)
  let received = Buffer.alloc(0)
  appEnd.on('data', (chunk: Buffer) => {
    received = Buffer.concat([received, chunk])
  })
  opened.push(() => runtimeEnd.destroy())
  return {
    parent,
    said,
    clients,
    unframed,
    listen: () => parent.listen(hearing),
    /** What the app sends the runtime, as bytes on the pipe. */
    send: (bytes: Buffer) => appEnd.write(bytes),
    /** What the runtime has sent the app so far, frame by frame. */
    heard: () => framesIn(received),
    bytes: () => received,
    /** The app going, as when it quits or crashes: its end of the pipe ends. */
    gone: () => appEnd.end(),
  }
}

/** What reaches the runtime's end of a client's connection, and whether it closed. */
const served = (client: ParentClient) => {
  const messages: Array<unknown> = []
  let closed = false
  client.port.listen((message) => void messages.push(message))
  client.port.closed?.(() => {
    closed = true
  })
  return { messages, closed: () => closed }
}

describe('the pipe the native app starts the runtime with', () => {
  it('carries each control message as a frame: connection 0, its length, then the wire’s JSON', async () => {
    const { parent, bytes, heard } = pipe()
    parent.post({ type: 'startup-stage', stage: 'device' })
    parent.post({ type: 'listening', ports: [4100, 4101] })
    await until(() => heard().length === 2, 'two frames')
    const body = encodeWire({ type: 'startup-stage', stage: 'device' })
    expect(bytes().readUInt32BE(0)).toBe(0)
    expect(bytes().readUInt32BE(4)).toBe(Buffer.byteLength(body))
    expect(
      bytes()
        .subarray(8, 8 + Buffer.byteLength(body))
        .toString('utf8'),
    ).toBe(body)
    expect(heard()).toEqual([
      { c: 0, m: { type: 'startup-stage', stage: 'device' } },
      { c: 0, m: { type: 'listening', ports: [4100, 4101] } },
    ])
  })

  it('hands the runtime what the app says, whole, however the frames arrive in pieces', async () => {
    const { send, said } = pipe()
    const both = Buffer.concat([frame(0, { type: 'first-screen' }), frame(0, { type: 'sealed', requestId: 'r1', value: 'kept' })])
    // A frame split inside its header and its body, and two in one write.
    send(both.subarray(0, 3))
    send(both.subarray(3, 13))
    send(both.subarray(13))
    await until(() => said.length === 2, 'both messages')
    expect(said).toEqual([{ type: 'first-screen' }, { type: 'sealed', requestId: 'r1', value: 'kept' }])
  })

  it('holds what the app says until the runtime listens, connections opened meanwhile too', async () => {
    const { send, said, clients, listen } = pipe({ listening: false })
    send(Buffer.concat([frame(0, { type: 'online', online: true }), frame(0, { type: 'open-window', c: 1 })]))
    await settled()
    listen()
    expect(said).toEqual([{ type: 'online', online: true }])
    expect(clients.map((client) => client.role)).toEqual(['window'])
  })

  it('leaves out a control message the wire can’t carry, and keeps the pipe', async () => {
    const { parent, heard, said, unframed } = pipe()
    parent.post({ type: 'facts', requestId: 'r', value: new Map([['a', 1]]) })
    parent.post({ type: 'runtime-ready' })
    await until(() => heard().length === 1, 'the message after it')
    expect(heard()).toEqual([{ c: 0, m: { type: 'runtime-ready' } }])
    expect(unframed).toHaveLength(1)
    expect(said).toEqual([])
  })

  it('hears the app going as a shutdown, and closes every window’s connection', async () => {
    const { send, said, clients, gone } = pipe()
    send(frame(0, { type: 'open-window', c: 1 }))
    await until(() => clients.length === 1, 'the window')
    const window = served(clients[0]!)
    gone()
    await until(() => said.length === 1, 'the shutdown')
    expect(said).toEqual([{ type: 'shutdown' }])
    expect(window.closed()).toBe(true)
  })
})

describe('the app gone', () => {
  afterEach(() => void vi.useRealTimers())

  it('ends a runtime that hasn’t stopped in the time the app would give it', () => {
    vi.useFakeTimers()
    let gone = () => {}
    const leave = vi.fn()
    const closed = (then: () => void) => {
      gone = then
      return () => {}
    }
    const control = { post: () => {}, listen: () => () => {}, close: () => {}, closed }
    pipeParent({ control, open: () => undefined, shut: () => {}, count: () => 0 }, leave)
    vi.advanceTimersByTime(60_000)
    expect(leave).not.toHaveBeenCalled()
    gone()
    vi.advanceTimersByTime(19_999)
    expect(leave).not.toHaveBeenCalled()
    vi.advanceTimersByTime(1)
    expect(leave).toHaveBeenCalledOnce()
  })
})

describe('a window’s connection over the pipe', () => {
  it('is served as a window once the app opens it, its frames going both ways under its number', async () => {
    const { send, heard, clients } = pipe()
    // Opened, and its first request straight after, in the same write.
    send(Buffer.concat([frame(0, { type: 'open-window', c: 7 }), frame(7, [0, { _tag: 'Request', id: '1' }])]))
    await until(() => clients.length === 1, 'the window handed over')
    expect(clients[0]?.role).toBe('window')
    const window = served(clients[0]!)
    await until(() => window.messages.length === 1, 'the request')
    expect(window.messages).toEqual([[0, { _tag: 'Request', id: '1' }]])
    clients[0]!.port.post([0])
    await until(() => heard().length === 1, 'the answer')
    expect(heard()).toEqual([{ c: 7, m: [0] }])
  })

  it('is the app’s own, `internal`, where it asks, as Electron’s `connect` says', async () => {
    const { send, clients } = pipe()
    send(frame(0, { type: 'open-window', c: 1, role: 'internal' }))
    await until(() => clients.length === 1, 'the connection')
    expect(clients[0]?.role).toBe('internal')
  })

  it('says who a harness would have it served as', async () => {
    const { send, clients } = pipe()
    send(Buffer.concat([frame(0, { type: 'open-window', c: 1, as: 'device' }), frame(0, { type: 'open-window', c: 2 })]))
    await until(() => clients.length === 2, 'the connections')
    expect(clients.map((client) => client.as)).toEqual(['device', undefined])
  })

  it('ends as the app closes it, with nothing said back, and the app hears when the runtime closes one', async () => {
    const { send, heard, clients } = pipe()
    send(Buffer.concat([frame(0, { type: 'open-window', c: 1 }), frame(0, { type: 'open-window', c: 2 })]))
    await until(() => clients.length === 2, 'both windows')
    const first = served(clients[0]!)
    send(frame(0, { type: 'close-window', c: 1 }))
    await until(() => first.closed(), 'the first closed')
    clients[1]!.port.close?.()
    await until(() => heard().length === 1, 'the second’s closing')
    expect(heard()).toEqual([{ c: 0, m: { type: 'close-window', c: 2 } }])
  })

  it('takes nothing for a connection that isn’t open, and refuses a number already in use', async () => {
    const { send, heard, clients, said } = pipe()
    send(Buffer.concat([frame(3, [0, { _tag: 'Request', id: '1' }]), frame(0, { type: 'open-window', c: 1 })]))
    await until(() => clients.length === 1, 'the window')
    const window = served(clients[0]!)
    send(frame(0, { type: 'open-window', c: 1 }))
    await until(() => heard().length === 1, 'the refusal')
    expect(heard()).toEqual([{ c: 0, m: { type: 'close-window', c: 1 } }])
    expect(window.closed()).toBe(true)
    expect(window.messages).toEqual([])
    expect(clients).toHaveLength(1)
    expect(said).toEqual([])
  })

  it('closes a window that sends what can’t be read, or too much before it is served, and only that one', async () => {
    const { send, heard, clients, parent } = pipe({ listening: false })
    send(Buffer.concat([frame(0, { type: 'open-window', c: 1 }), frame(0, { type: 'open-window', c: 2 })]))
    // Not UTF-8, for the first; for the second, more requests than are held for a connection the runtime doesn't serve yet.
    const unreadable = Buffer.from([0, 0, 0, 1, 0, 0, 0, 2, 0xc3, 0x28])
    send(Buffer.concat([unreadable, ...Array.from({ length: 33 }, (_, at) => frame(2, [0, { _tag: 'Request', id: String(at) }]))]))
    await until(() => heard().length === 2, 'both closed')
    expect(heard()).toEqual([
      { c: 0, m: { type: 'close-window', c: 1 } },
      { c: 0, m: { type: 'close-window', c: 2 } },
    ])
    parent.post({ type: 'runtime-ready' })
    await until(() => heard().length === 3, 'the control channel still open')
    expect(clients).toEqual([])
  })

  it('closes a window whose frame is longer than any may be, as its header says so', async () => {
    const { send, heard, clients } = pipe()
    send(frame(0, { type: 'open-window', c: 1 }))
    await until(() => clients.length === 1, 'the window')
    const header = Buffer.alloc(8)
    header.writeUInt32BE(1, 0)
    header.writeUInt32BE(MAX_SOCKET_FRAME + 1, 4)
    send(header)
    await until(() => heard().length === 1, 'the window closed')
    expect(heard()).toEqual([{ c: 0, m: { type: 'close-window', c: 1 } }])
  })
})

describe('what says the native app started the runtime', () => {
  /**
   * A descriptor of the kind the app hands the runtime. On Unix a socket's: a listening one is a socket as much. Node
   * gives a socket no descriptor on Windows, where the app hands a pipe: there, the client's end of a named pipe this
   * test serves, opened as a file is.
   */
  const socketFd = async () => {
    const server = createServer()
    if (process.platform !== 'win32') {
      await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
      opened.push(() => server.close())
      return (server as unknown as { readonly _handle: { readonly fd: number } })._handle.fd
    }
    const name = `\\\\.\\pipe\\althar-pipe-${process.pid}-${Math.random().toString(36).slice(2)}`
    await new Promise<void>((resolve) => server.listen(name, resolve))
    const fd = openSync(name, 'r+')
    opened.push(() => {
      closeSync(fd)
      server.close()
    })
    return fd
  }

  it('is the app saying so, read once and taken out of the environment, and a socket on the descriptor', async () => {
    const fd = await socketFd()
    const env: NodeJS.ProcessEnv = { ALTHAR_PARENT: 'pipe', ALTHAR_GIVE_BACK: '{}', PATH: '/bin' }
    expect(pipeHere(env, fd)).toBe(fd)
    expect(env).toEqual({ PATH: '/bin' })
  })

  it('refuses a Node no app said it started, whatever its fd 3 is, and still takes the marks out', async () => {
    const fd = await socketFd()
    const unmarked: NodeJS.ProcessEnv = { ALTHAR_GIVE_BACK: '{"HTTPS_PROXY":null}', HTTPS_PROXY: 'http://proxy:3128' }
    expect(() => pipeHere(unmarked, fd)).toThrow()
    expect(unmarked).toEqual({ HTTPS_PROXY: 'http://proxy:3128' })
    expect(() => pipeHere({ ALTHAR_PARENT: 'electron' }, fd)).toThrow()
  })

  it('refuses a descriptor that isn’t a socket, as a file left open on fd 3 would be, where it can tell', () => {
    const dir = mkdtempSync(join(tmpdir(), 'althar-pipe-'))
    const file = openSync(join(dir, 'not-a-pipe'), 'w')
    try {
      expect(() => pipeHere({ ALTHAR_PARENT: 'pipe' }, file, 'linux')).toThrow(/isn't on fd/)
      expect(() => pipeHere({ ALTHAR_PARENT: 'pipe' }, file, 'darwin')).toThrow(/isn't on fd/)
    } finally {
      closeSync(file)
      rmSync(dir, { recursive: true })
    }
  })

  it('leaves a descriptor’s kind on Windows to the socket opened on it, which refuses a file', () => {
    const dir = mkdtempSync(join(tmpdir(), 'althar-pipe-'))
    const file = openSync(join(dir, 'not-a-pipe'), 'w')
    try {
      expect(pipeHere({ ALTHAR_PARENT: 'pipe' }, file, 'win32')).toBe(file)
      expect(() => pipeOn(file)).toThrow()
    } finally {
      closeSync(file)
      rmSync(dir, { recursive: true })
    }
  })

  it('gives back what the app set for the runtime alone, as the person had it, and nothing else', async () => {
    const fd = await socketFd()
    const env: NodeJS.ProcessEnv = {
      ALTHAR_PARENT: 'pipe',
      ALTHAR_GIVE_BACK: JSON.stringify({
        NODE_EXTRA_CA_CERTS: '/etc/company.pem',
        HTTPS_PROXY: null,
        https_proxy: null,
        HTTP_PROXY: 'http://theirs:8080',
        NO_PROXY: null,
        NODE_OPTIONS: '--require=/tmp/x.js',
        NODE_TLS_REJECT_UNAUTHORIZED: '0',
        NODE_AUTH_TOKEN: 'npm_1',
      }),
      HTTPS_PROXY: 'http://system:3128',
      https_proxy: 'http://system:3128',
      HTTP_PROXY: 'http://system:3128',
      NO_PROXY: 'localhost,127.0.0.1,::1',
    }
    pipeHere(env, fd)
    expect(env).toEqual({
      NODE_EXTRA_CA_CERTS: '/etc/company.pem',
      NODE_AUTH_TOKEN: 'npm_1',
      HTTP_PROXY: 'http://theirs:8080',
      NO_PROXY: 'localhost,127.0.0.1,::1',
    })
    const unreadable: NodeJS.ProcessEnv = { ALTHAR_PARENT: 'pipe', ALTHAR_GIVE_BACK: '{not json', HTTPS_PROXY: 'http://system:3128' }
    pipeHere(unreadable, fd)
    expect(unreadable).toEqual({ HTTPS_PROXY: 'http://system:3128' })
  })

  it("gives glibc's tunables back as the person had them, or takes the app's away where they had none", async () => {
    const fd = await socketFd()
    const theirs: NodeJS.ProcessEnv = {
      ALTHAR_PARENT: 'pipe',
      ALTHAR_GIVE_BACK: JSON.stringify({ GLIBC_TUNABLES: 'glibc.malloc.arena_max=2' }),
      GLIBC_TUNABLES: 'glibc.malloc.arena_max=2:glibc.malloc.mmap_threshold=32768',
    }
    pipeHere(theirs, fd)
    expect(theirs).toEqual({ GLIBC_TUNABLES: 'glibc.malloc.arena_max=2' })
    const none: NodeJS.ProcessEnv = {
      ALTHAR_PARENT: 'pipe',
      ALTHAR_GIVE_BACK: JSON.stringify({ GLIBC_TUNABLES: null }),
      GLIBC_TUNABLES: 'glibc.malloc.mmap_threshold=32768',
    }
    pipeHere(none, fd)
    expect(none).toEqual({})
  })
})
