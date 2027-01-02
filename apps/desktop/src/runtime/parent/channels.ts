import { decodeWire, encodeWire, type PortLike } from '@althar/contracts'
import { MAX_SOCKET_FRAME } from '@althar/transport-node'
import type { Readable, Writable } from 'node:stream'

/*
 * Every connection between the native app and the runtime, over the one pipe the app starts the runtime with
 * (pipeParent.ts): its control messages, and each window's connection to the API. A window's connection never has a
 * socket or a pipe of its own that someone else could find, take first or reach: agents run as the same person, as the
 * runtime's children. So each frame says whose it is: four bytes of the connection's number, four of the body's length,
 * both big-endian, then the body, the contract's wire JSON (`encodeWire`), the same body a workspace's socket sends
 * after its four bytes of length (`streamPort`). Connection 0 is the control channel; the app numbers each other as it
 * opens it.
 */

/** The control channel's number. */
export const CONTROL = 0
const HEADER = 8
/** Messages a connection holds until the runtime listens to it, as a workspace's socket holds them. */
const MOST_HELD = 32
/** What may wait to be written before the app is taken to have stopped reading. */
const MAX_WRITE_BUFFER = 128 * 1024 * 1024

/** One connection's end of the pipe. */
export interface Channel extends PortLike {
  close(): void
  closed(handler: () => void): () => void
}

/** The pipe, as its connections. */
export interface Channels {
  readonly control: Channel
  /** A connection the app opened, by its number: undefined where that number is the control's or is open already. */
  readonly open: (id: number) => Channel | undefined
  /** Closes a connection the app closed: its port hears it go, and nothing is said back. */
  readonly shut: (id: number) => void
  /** How many connections but the control's are open. */
  readonly count: () => number
}

/**
 * The connections over `readable` and `writable`. One the runtime closes is said to the app on the control channel,
 * `close-window` with its number; one the app closed (`shut`) is not. A control message the wire can't carry is left
 * out, never the pipe, and said through `unframed`. Anything out of step on the pipe itself, or on the control channel,
 * closes every connection, the control's too: the parent takes that as the app gone.
 */
export const channelsOver = (
  { readable, writable }: { readonly readable: Readable; readonly writable: Writable },
  unframed: (message: unknown) => void = () => {},
): Channels => {
  let ended = false
  const ports = new Map<number, ReturnType<typeof channel>>()

  const end = () => {
    if (ended) return
    ended = true
    readable.off('data', receive)
    // Each leaves the map as it goes, which a Map lets an iteration over it do.
    for (const port of ports.values()) port.gone()
    ports.clear()
    readable.destroy()
    writable.destroy()
  }

  const write = (id: number, message: unknown) => {
    if (ended) return
    const body = Buffer.from(encodeWire(message))
    if (body.length > MAX_SOCKET_FRAME) throw new Error('A message too large for a frame')
    if (writable.writableLength + body.length + HEADER > MAX_WRITE_BUFFER) return end()
    const header = Buffer.alloc(HEADER)
    header.writeUInt32BE(id, 0)
    header.writeUInt32BE(body.length, 4)
    writable.cork()
    writable.write(header)
    writable.write(body)
    writable.uncork()
  }

  /** A connection's port: what comes for it is held until it is listened to, in order, then handed on as it comes. */
  const channel = (id: number) => {
    let listener: ((message: unknown) => void) | undefined
    const held: Array<{ readonly message: unknown; readonly bytes: number }> = []
    let heldBytes = 0
    let open = true
    let draining = false
    const closed = new Set<() => void>()
    const gone = () => {
      if (!open) return
      open = false
      listener = undefined
      held.length = 0
      heldBytes = 0
      ports.delete(id)
      for (const handler of closed) handler()
      closed.clear()
    }
    const drain = () => {
      if (draining || !open || listener === undefined || held.length === 0) return
      draining = true
      // Handed on after `listen` has returned, so a listener has its stop function by its first message.
      queueMicrotask(() => {
        try {
          while (open && listener !== undefined && held.length > 0) {
            const next = held.shift()!
            heldBytes -= next.bytes
            listener(next.message)
          }
        } catch {
          port.close()
        } finally {
          draining = false
          drain()
        }
      })
    }
    const port: Channel = {
      post: (message) => {
        if (!open) return
        try {
          write(id, message)
        } catch {
          if (id === CONTROL) unframed(message)
          else port.close()
        }
      },
      listen: (handler) => {
        if (listener !== undefined) throw new Error('A connection on the pipe can have only one listener')
        listener = handler
        drain()
        return () => {
          if (listener === handler) listener = undefined
        }
      },
      closed: (handler) => {
        if (!open) queueMicrotask(handler)
        else closed.add(handler)
        return () => void closed.delete(handler)
      },
      close: () => {
        if (!open) return
        gone()
        if (id === CONTROL) end()
        else write(CONTROL, { type: 'close-window', c: id })
      },
    }
    const arrived = (message: unknown, bytes: number) => {
      if (!open) return
      if (listener !== undefined && held.length === 0 && !draining) return listener(message)
      held.push({ message, bytes })
      heldBytes += bytes
      if (held.length > MOST_HELD || heldBytes > MAX_SOCKET_FRAME) return port.close()
      drain()
    }
    return { port, arrived, gone }
  }

  // Reading: a header, then its body, however the pipe splits them; a body too long for a frame is passed over unread.
  const header = Buffer.alloc(HEADER)
  let headerAt = 0
  let id = 0
  let length = 0
  let body: Buffer | undefined
  let received = 0
  let skipping = 0
  const receive = (data: Buffer) => {
    let at = 0
    while (at < data.length && !ended) {
      if (skipping > 0) {
        const take = Math.min(skipping, data.length - at)
        skipping -= take
        at += take
        continue
      }
      if (headerAt < HEADER) {
        const take = Math.min(HEADER - headerAt, data.length - at)
        data.copy(header, headerAt, at, at + take)
        headerAt += take
        at += take
        if (headerAt < HEADER) continue
        id = header.readUInt32BE(0)
        length = header.readUInt32BE(4)
        if (length === 0 || length > MAX_SOCKET_FRAME) {
          // The control channel out of step is the pipe out of step; a window's is that window's alone.
          if (id === CONTROL) return end()
          headerAt = 0
          skipping = length
          ports.get(id)?.port.close()
          continue
        }
        // One allocation bounds memory however finely the app splits a frame.
        body = Buffer.allocUnsafe(length)
        received = 0
      }
      const take = Math.min(length - received, data.length - at)
      data.copy(body!, received, at, at + take)
      received += take
      at += take
      if (received < length) continue
      const whose = ports.get(id)
      const bytes = length
      const text = body!
      headerAt = 0
      body = undefined
      // Frames for a connection that isn't open, as one that just closed, go nowhere.
      if (whose === undefined) continue
      let message: unknown
      try {
        message = decodeWire(new TextDecoder('utf-8', { fatal: true }).decode(text))
      } catch {
        whose.port.close()
        continue
      }
      try {
        whose.arrived(message, bytes)
      } catch {
        whose.port.close()
      }
    }
  }

  const control = channel(CONTROL)
  ports.set(CONTROL, control)
  readable.on('data', receive)
  readable.once('end', end)
  readable.once('close', end)
  readable.on('error', end)
  if (!Object.is(writable, readable)) writable.on('error', end)
  writable.once('close', end)

  return {
    control: control.port,
    open: (number) => {
      if (ended || number === CONTROL || ports.has(number)) return undefined
      const made = channel(number)
      ports.set(number, made)
      return made.port
    },
    shut: (number) => {
      if (number !== CONTROL) ports.get(number)?.gone()
    },
    count: () => ports.size - (ports.has(CONTROL) ? 1 : 0),
  }
}
