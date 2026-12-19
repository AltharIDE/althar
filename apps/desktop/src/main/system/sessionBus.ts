import { connect } from 'node:net'

/*
 * A connection of main's own to the session's D-Bus, for what lasts only as
 * long as the connection that asked for it: the Inhibit portal holds this
 * computer awake until the request is closed or its connection ends
 * (attention/inhibit.ts). gdbus, which main runs for its one-off reads, ends
 * its connection as it exits, so it can't hold one. Only what that needs of
 * the protocol: the EXTERNAL sign-in, calls whose arguments are strings,
 * object paths, numbers and a dictionary of strings, and the first value of
 * what comes back. Every message is a few hundred bytes.
 */

/** An argument of a call, by its D-Bus type: a string, an object path, a signature, a number, or a dictionary of strings. */
export type Argument = readonly ['s' | 'o' | 'g', string] | readonly ['u', number] | readonly ['a{sv}', Readonly<Record<string, string>>]

/** A method to call. */
export interface Call {
  readonly destination: string
  readonly path: string
  readonly interface: string
  readonly member: string
  readonly body?: ReadonlyArray<Argument>
}

/** What came over the bus: a call, a call's return or error, or a signal, with the first value of its body where that is a string or a number. */
export interface Heard {
  readonly kind: 'call' | 'return' | 'error' | 'signal'
  readonly serial: number
  /** The serial of the call a return or an error answers. */
  readonly replyTo?: number
  readonly path?: string
  readonly interface?: string
  readonly member?: string
  /** An error's name, `org.freedesktop.DBus.Error.ServiceUnknown`. */
  readonly error?: string
  readonly first?: string | number
}

export interface SessionBus {
  /** This connection's own name on the bus, as Hello gave it: `:1.42`. */
  readonly name: string
  /** Calls a method: the first value it returns; fails with the error's name and message. */
  readonly call: (call: Call) => Promise<string | number | undefined>
  /** Posts a call, waiting for no answer. */
  readonly post: (call: Call) => void
  /** Hears each signal the bus routes here, as it comes, until the connection ends. */
  readonly signals: (listener: (signal: Heard) => void) => void
  /** Settles as the connection ends, whichever side ended it. */
  readonly closed: Promise<void>
  /** Ends the connection, once what was sent is written. */
  readonly close: () => void
}

/** The bus itself, as a call names it: Hello, AddMatch. */
export const BUS = { destination: 'org.freedesktop.DBus', path: '/org/freedesktop/DBus', interface: 'org.freedesktop.DBus' }

const KINDS = { 1: 'call', 2: 'return', 3: 'error', 4: 'signal' } as const
const KIND_CODES = { call: 1, return: 2, error: 3, signal: 4 } as const
/** The header's fields, by their codes. */
const FIELD = { path: 1, interface: 2, member: 3, error: 4, replyTo: 5, destination: 6, signature: 8 } as const
const LITTLE = 0x6c
const BIG = 0x42
/** The longest message read: what this asks for is answered in a few hundred bytes, and anything far past that is a bus gone wrong. */
const LONGEST = 1 << 20

const alignUp = (at: number, to: number) => Math.ceil(at / to) * to

/** Writes D-Bus's wire format, little-endian, each value aligned from the start of what it writes. */
const writer = () => {
  const bytes: Array<number> = []
  const pad = (to: number) => {
    while (bytes.length % to !== 0) bytes.push(0)
  }
  const word = (value: number) => [value & 0xff, (value >>> 8) & 0xff, (value >>> 16) & 0xff, (value >>> 24) & 0xff]
  const uint32 = (value: number) => {
    pad(4)
    bytes.push(...word(value))
  }
  const text = (value: string) => {
    const utf8 = Buffer.from(value, 'utf8')
    uint32(utf8.length)
    bytes.push(...utf8, 0)
  }
  const signature = (value: string) => bytes.push(value.length, ...Buffer.from(value, 'ascii'), 0)
  /** An array whose entries each start on `to`: its length in bytes, counted from after the padding before the first. */
  const array = (to: number, entries: () => void) => {
    uint32(0)
    const at = bytes.length - 4
    pad(to)
    const start = bytes.length
    entries()
    bytes.splice(at, 4, ...word(bytes.length - start))
  }
  const value = (argument: Argument) => {
    if (argument[0] === 'u') return uint32(argument[1])
    if (argument[0] === 'g') return signature(argument[1])
    if (argument[0] === 'a{sv}') {
      const entries = Object.entries(argument[1])
      return array(8, () => {
        for (const [key, one] of entries) {
          pad(8)
          text(key)
          signature('s')
          text(one)
        }
      })
    }
    text(argument[1])
  }
  return { bytes, pad, signature, uint32, array, value }
}

/** A message as it goes on the wire: a call, or a return, an error or a signal as a bus or a peer sends one. */
export interface Message {
  readonly kind: Heard['kind']
  readonly serial: number
  readonly replyTo?: number
  readonly destination?: string
  readonly path?: string
  readonly interface?: string
  readonly member?: string
  readonly error?: string
  readonly body?: ReadonlyArray<Argument>
}

/** A message, as it goes on the wire, little-endian. */
export const encodeMessage = (message: Message): Buffer => {
  const body = writer()
  for (const argument of message.body ?? []) body.value(argument)
  const fields: Array<readonly [number, Argument]> = []
  if (message.path !== undefined) fields.push([FIELD.path, ['o', message.path]])
  if (message.destination !== undefined) fields.push([FIELD.destination, ['s', message.destination]])
  if (message.interface !== undefined) fields.push([FIELD.interface, ['s', message.interface]])
  if (message.member !== undefined) fields.push([FIELD.member, ['s', message.member]])
  if (message.error !== undefined) fields.push([FIELD.error, ['s', message.error]])
  if (message.replyTo !== undefined) fields.push([FIELD.replyTo, ['u', message.replyTo]])
  if (message.body !== undefined && message.body.length > 0)
    fields.push([FIELD.signature, ['g', message.body.map(([type]) => type).join('')]])
  const head = writer()
  head.bytes.push(LITTLE, KIND_CODES[message.kind], 0, 1)
  head.uint32(body.bytes.length)
  head.uint32(message.serial)
  head.array(8, () => {
    for (const [code, argument] of fields) {
      head.pad(8)
      head.bytes.push(code)
      head.signature(argument[0])
      head.value(argument)
    }
  })
  // The body starts on 8, so what it wrote from its own start lines up.
  head.pad(8)
  return Buffer.from([...head.bytes, ...body.bytes])
}

/** How long the message at the start of `buffer` is, once enough of it has come to say; it fails where it isn't a message. */
export const messageLength = (buffer: Buffer): number | undefined => {
  if (buffer.length < 16) return undefined
  if (buffer[0] !== LITTLE && buffer[0] !== BIG) throw new Error('Not a D-Bus message')
  const u32 = (at: number) => (buffer[0] === LITTLE ? buffer.readUInt32LE(at) : buffer.readUInt32BE(at))
  const length = alignUp(16 + u32(12), 8) + u32(4)
  if (length > LONGEST) throw new Error(`A D-Bus message of ${length} bytes`)
  return length
}

/** Reads a whole message: what it is, and the first value of its body where that is a string or a number. */
export const readMessage = (message: Buffer): Heard => {
  const little = message[0] === LITTLE
  let at = 0
  const uint32 = () => {
    at = alignUp(at, 4)
    const value = little ? message.readUInt32LE(at) : message.readUInt32BE(at)
    at += 4
    return value
  }
  const text = () => {
    const length = uint32()
    const value = message.toString('utf8', at, at + length)
    at += length + 1
    return value
  }
  const signature = () => {
    const length = message[at] ?? 0
    const value = message.toString('ascii', at + 1, at + 1 + length)
    at += length + 2
    return value
  }
  const one = (type: string | undefined) =>
    type === 'u' ? uint32() : type === 's' || type === 'o' ? text() : type === 'g' ? signature() : undefined
  const end = 16 + (little ? message.readUInt32LE(12) : message.readUInt32BE(12))
  const fields = new Map<number, string | number>()
  at = 16
  while (at < end) {
    at = alignUp(at, 8)
    const code = message[at] ?? 0
    at += 1
    const type = signature()
    const value = one(type)
    // Every field the protocol has is one of these; another can't be stepped over without reading it.
    if (value === undefined) throw new Error(`A D-Bus header field of type ${type}`)
    fields.set(code, value)
  }
  at = alignUp(end, 8)
  const string = (code: number) => {
    const value = fields.get(code)
    return typeof value === 'string' ? value : undefined
  }
  const replyTo = fields.get(FIELD.replyTo)
  const [path, named, member, error] = [string(FIELD.path), string(FIELD.interface), string(FIELD.member), string(FIELD.error)]
  const first = one(string(FIELD.signature)?.[0])
  return {
    kind: KINDS[message[1] as keyof typeof KINDS] ?? 'call',
    serial: little ? message.readUInt32LE(8) : message.readUInt32BE(8),
    ...(typeof replyTo === 'number' ? { replyTo } : {}),
    ...(path === undefined ? {} : { path }),
    ...(named === undefined ? {} : { interface: named }),
    ...(member === undefined ? {} : { member }),
    ...(error === undefined ? {} : { error }),
    ...(first === undefined ? {} : { first }),
  }
}

/** Unescapes a value of a bus address, `%2f` for `/`; as it is where it doesn't unescape. */
const unescaped = (value: string) => {
  try {
    return decodeURIComponent(value)
  } catch {
    return value
  }
}

/**
 * The socket a bus address names (`unix:path=/run/user/1000/bus`, `unix:abstract=/tmp/dbus-…`), the first of several
 * that is one; undefined where none is.
 */
export const socketOf = (address: string | undefined): string | undefined => {
  for (const one of (address ?? '').split(';')) {
    const colon = one.indexOf(':')
    if (one.slice(0, colon) !== 'unix') continue
    const keys = new Map(
      one
        .slice(colon + 1)
        .split(',')
        .map((pair) => [pair.slice(0, pair.indexOf('=')), unescaped(pair.slice(pair.indexOf('=') + 1))] as const),
    )
    const path = keys.get('path')
    if (path !== undefined && path !== '') return path
    const abstract = keys.get('abstract')
    if (abstract !== undefined && abstract !== '') return `\0${abstract}`
  }
  return undefined
}

/**
 * Connects to the session's bus, as `address` names it (`DBUS_SESSION_BUS_ADDRESS`), signed in as the user `uid` is, and
 * says Hello; fails where there is no bus, it won't have this user, or it doesn't answer as a bus does.
 */
export const connectSessionBus = (address = process.env.DBUS_SESSION_BUS_ADDRESS, uid = process.getuid?.() ?? 0): Promise<SessionBus> => {
  const path = socketOf(address)
  if (path === undefined) return Promise.reject(new Error('No session bus to connect to'))
  const socket = connect({ path })
  const answers = new Map<number, { readonly answered: (heard: Heard) => void; readonly failed: (error: Error) => void }>()
  const listeners = new Set<(signal: Heard) => void>()
  /* Messages wait until the bus has signed this in: none may go before BEGIN. */
  let waiting: Array<Buffer> | undefined = []
  let serial = 0
  let pending = Buffer.alloc(0)
  let ended: Error | undefined

  const call = (one: Call) =>
    new Promise<string | number | undefined>((resolve, reject) => {
      if (ended !== undefined) return reject(ended)
      serial += 1
      answers.set(serial, {
        answered: (heard) =>
          heard.kind === 'error' ? reject(new Error(`${heard.error ?? 'An error'}: ${String(heard.first ?? '')}`)) : resolve(heard.first),
        failed: reject,
      })
      const message = encodeMessage({ kind: 'call', serial, ...one })
      if (waiting === undefined) socket.write(message)
      else waiting.push(message)
    })

  const heard = (message: Heard) => {
    if (message.kind === 'signal') for (const listener of listeners) listener(message)
    const answer = message.replyTo === undefined ? undefined : answers.get(message.replyTo)
    if (answer === undefined || message.replyTo === undefined) return
    answers.delete(message.replyTo)
    answer.answered(message)
  }

  /** What has come, read as far as it goes: the sign-in's answer, then whole messages. */
  const read = () => {
    if (waiting !== undefined) {
      const line = pending.indexOf('\r\n')
      if (line === -1) return
      const said = pending.toString('ascii', 0, line)
      if (!said.startsWith('OK ')) throw new Error(`The session bus said ${said.slice(0, 80)}`)
      pending = pending.subarray(line + 2)
      socket.write(Buffer.concat([Buffer.from('BEGIN\r\n', 'ascii'), ...waiting]))
      waiting = undefined
    }
    for (let length = messageLength(pending); length !== undefined && pending.length >= length; length = messageLength(pending)) {
      const message = readMessage(pending.subarray(0, length))
      pending = pending.subarray(length)
      heard(message)
    }
  }

  const closed = new Promise<void>((resolve) => {
    socket.on('close', () => {
      ended ??= new Error('The session bus connection closed')
      for (const answer of answers.values()) answer.failed(ended)
      answers.clear()
      listeners.clear()
      resolve()
    })
  })
  socket.on('error', (error) => {
    ended ??= error
  })
  socket.on('data', (chunk: Buffer) => {
    pending = Buffer.concat([pending, chunk])
    try {
      read()
    } catch (error) {
      socket.destroy(error instanceof Error ? error : new Error(String(error)))
    }
  })
  // The sign-in: a nul, then this process's user id, in hex of its decimal digits.
  socket.write(`\0AUTH EXTERNAL ${Buffer.from(String(uid), 'ascii').toString('hex')}\r\n`)

  return call({ ...BUS, member: 'Hello' }).then(
    (name) => ({
      name: String(name),
      call,
      post: (one) => void call(one).catch(() => undefined),
      signals: (listener) => void listeners.add(listener),
      closed,
      close: () => {
        if (!socket.destroyed) socket.end(() => socket.destroy())
      },
    }),
    (error: unknown) => {
      socket.destroy()
      throw error
    },
  )
}
