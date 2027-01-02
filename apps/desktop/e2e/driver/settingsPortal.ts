import { type ChildProcess, spawn } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { connect, type Socket } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

/*
 * A Linux desktop's Settings portal, as far as its colour scheme, its accent, its animations and its caret go, on a session bus of its
 * own: what a spec has the desktop say, both apps hear as they hear GNOME or KDE. It speaks D-Bus itself, so it needs only `dbus-daemon`.
 * Anything else asked of the portal is answered as one that doesn't have it does.
 */

const PORTAL = 'org.freedesktop.portal.Desktop'
const PATH = '/org/freedesktop/portal/desktop'
const SETTINGS = 'org.freedesktop.portal.Settings'
const NAMESPACE = 'org.freedesktop.appearance'
const [SCHEME, ACCENT] = ['color-scheme', 'accent-color']
/** Where GNOME keeps whether it animates. */
const [GNOME, ANIMATES] = ['org.gnome.desktop.interface', 'enable-animations']
/** And how its fields' carets blink: whether they do, and how long both phases take together, in milliseconds. */
const [BLINKS, BLINK_TIME] = ['cursor-blink', 'cursor-blink-time']
const spaceOf = (key: string | undefined) => (key === ANIMATES || key === BLINKS || key === BLINK_TIME ? GNOME : NAMESPACE)

/** What the portal's interface looks like, which `gdbus call` reads before it calls. */
const INTERFACE = `<node><interface name="${SETTINGS}">
<method name="ReadOne"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method>
<method name="Read"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method>
<signal name="SettingChanged"><arg type="s"/><arg type="s"/><arg type="v"/></signal>
</interface></node>`

/** Red, green and blue, each from 0 to 1. */
type Colour = readonly [number, number, number]

/** A message's bytes as D-Bus lays them out, little-endian, each value where its alignment has it. */
class Laid {
  #bytes: Array<number> = []
  align(to: number) {
    while (this.#bytes.length % to !== 0) this.#bytes.push(0)
    return this
  }
  byte(value: number) {
    this.#bytes.push(value)
    return this
  }
  uint32(value: number) {
    this.align(4)
    for (const shift of [0, 8, 16, 24]) this.#bytes.push((value >>> shift) & 0xff)
    return this
  }
  string(value: string) {
    const bytes = Buffer.from(value)
    this.uint32(bytes.length)
    this.#bytes.push(...bytes, 0)
    return this
  }
  signature(value: string) {
    const bytes = Buffer.from(value)
    this.#bytes.push(bytes.length, ...bytes, 0)
    return this
  }
  /** A structure of three doubles, as a colour is. */
  colour(channels: Colour) {
    this.align(8)
    for (const channel of channels) {
      const bytes = Buffer.alloc(8)
      bytes.writeDoubleLE(channel)
      this.#bytes.push(...bytes)
    }
    return this
  }
  bytes() {
    return Buffer.from(this.#bytes)
  }
}

const CALL = 1
const RETURN = 2
const ERROR = 3
const SIGNAL = 4

/** A header's fields, by their codes. */
const FIELD = { path: 1, interface: 2, member: 3, error: 4, reply: 5, destination: 6, sender: 7, signature: 8 } as const

interface Fields {
  readonly path?: string
  readonly interface?: string
  readonly member?: string
  readonly error?: string
  readonly reply?: number
  readonly destination?: string
  readonly signature?: string
}

const messageOf = (type: number, serial: number, fields: Fields, body: Laid): Buffer => {
  const array = new Laid()
  for (const [name, value] of Object.entries(fields) as ReadonlyArray<[keyof Fields, string | number]>) {
    array.align(8).byte(FIELD[name])
    if (name === 'reply') array.signature('u').uint32(Number(value))
    else if (name === 'signature') array.signature('g').signature(String(value))
    else array.signature(name === 'path' ? 'o' : 's').string(String(value))
  }
  const [header, sent] = [array.bytes(), body.bytes()]
  const start = new Laid().byte('l'.charCodeAt(0)).byte(type).byte(0).byte(1).uint32(sent.length).uint32(serial).uint32(header.length)
  const head = Buffer.concat([start.bytes(), header])
  return Buffer.concat([head, Buffer.alloc((8 - (head.length % 8)) % 8), sent])
}

/** The first whole message in `held`, as much of it as is answered here, and how long it is; none until all of it came. */
const readMessage = (held: Buffer) => {
  if (held.length < 16) return undefined
  const little = held[0] === 'l'.charCodeAt(0)
  const uint32 = (at: number) => (little ? held.readUInt32LE(at) : held.readUInt32BE(at))
  const to = (at: number, by: number) => Math.ceil(at / by) * by
  const end = 16 + uint32(12)
  const [body, length] = [to(end, 8), to(end, 8) + uint32(4)]
  if (held.length < length) return undefined
  const said: Record<number, string | number> = {}
  for (let at = 16; at < end;) {
    at = to(at, 8)
    const code = held[at] ?? 0
    const type = String.fromCharCode(held[at + 2] ?? 0)
    at += 4
    if (type === 'u') {
      said[code] = uint32(at)
      at += 4
    } else if (type === 'g') {
      const size = held[at] ?? 0
      said[code] = held.toString('utf8', at + 1, at + 1 + size)
      at += size + 2
    } else {
      const size = uint32(at)
      said[code] = held.toString('utf8', at + 4, at + 4 + size)
      at += size + 5
    }
  }
  /** The strings its body starts with. */
  const strings = (count: number) => {
    const read: Array<string> = []
    for (let at = body; read.length < count;) {
      at = to(at, 4)
      const size = uint32(at)
      read.push(held.toString('utf8', at + 4, at + 4 + size))
      at += size + 5
    }
    return read
  }
  return {
    length,
    type: held[1],
    serial: uint32(8),
    member: said[FIELD.member],
    sender: said[FIELD.sender],
    signature: said[FIELD.signature] ?? '',
    strings,
  }
}

export interface SettingsPortal {
  /** What an app is started with to be on this desktop. */
  readonly env: Record<string, string>
  /** The desktop goes light or dark, as its own settings have it. */
  say(scheme: 'light' | 'dark'): void
  /** The person picks another accent there. */
  colour(accent: Colour): void
  /** The person turns the desktop's animations off, or on again. */
  animate(on: boolean): void
  /** The person has the caret blink in so many milliseconds, shown and hidden, or not at all. */
  blink(time: number | false): void
  close(): void
}

const numberOf = (scheme: 'light' | 'dark') => (scheme === 'dark' ? 1 : 2)

/** A session bus for a spec, and on it a desktop's Settings portal that says `scheme`, and `accent` where it has one. */
export const settingsPortal = async (scheme: 'light' | 'dark', accent?: Colour): Promise<SettingsPortal> => {
  const socket = join(mkdtempSync(join(tmpdir(), 'althar-bus-')), 'bus')
  const address = `unix:path=${socket}`
  const bus: ChildProcess = spawn('dbus-daemon', ['--session', '--nofork', '--nopidfile', `--address=${address}`, '--print-address'], {
    stdio: ['ignore', 'pipe', 'ignore'],
  })
  await new Promise<void>((done, fail) => {
    bus.once('error', fail)
    bus.once('exit', (code) => fail(new Error(`dbus-daemon ended with ${code}`)))
    bus.stdout?.once('data', () => done())
  })
  let [now, chosen, animates, serial] = [numberOf(scheme), accent, true, 0]
  let [blinks, blinkTime] = [true, 1200]
  /** A setting's value, as a variant; none for one this desktop hasn't. */
  const valueOf = (key: string | undefined, value: Laid) => {
    if (key === SCHEME) return value.signature('u').uint32(now)
    if (key === ANIMATES) return value.signature('b').uint32(animates ? 1 : 0)
    if (key === BLINKS) return value.signature('b').uint32(blinks ? 1 : 0)
    if (key === BLINK_TIME) return value.signature('i').uint32(blinkTime)
    return key === ACCENT && chosen !== undefined ? value.signature('(ddd)').colour(chosen) : undefined
  }
  const line: Socket = connect(socket)
  const send = (type: number, fields: Fields, body = new Laid()) => line.write(messageOf(type, ++serial, fields, body))
  await new Promise<void>((done, fail) => {
    line.once('error', fail)
    let [held, authorized] = [Buffer.alloc(0), false]
    const daemon = { path: '/org/freedesktop/DBus', interface: 'org.freedesktop.DBus', destination: 'org.freedesktop.DBus' }
    line.on('connect', () => line.write(`\0AUTH EXTERNAL ${Buffer.from(String(process.getuid?.() ?? 0)).toString('hex')}\r\n`))
    line.on('data', (more) => {
      held = Buffer.concat([held, more])
      if (!authorized) {
        const end = held.indexOf('\r\n')
        if (end < 0) return
        if (!held.toString('utf8', 0, end).startsWith('OK ')) return fail(new Error(`The bus refused: ${held.toString()}`))
        held = held.subarray(end + 2)
        authorized = true
        line.write('BEGIN\r\n')
        send(CALL, { ...daemon, member: 'Hello' })
        send(CALL, { ...daemon, member: 'RequestName', signature: 'su' }, new Laid().string(PORTAL).uint32(0))
      }
      for (let one = readMessage(held); one !== undefined; one = readMessage(held)) {
        held = held.subarray(one.length)
        // The second answer is the name's: from here on an app that asks finds the portal.
        if (one.type === RETURN && one.signature === 'u') done()
        if (one.type !== CALL) continue
        const answered = { reply: one.serial, destination: String(one.sender) }
        if (one.member === 'Introspect') send(RETURN, { ...answered, signature: 's' }, new Laid().string(INTERFACE))
        else {
          const [space, key] = one.member === 'ReadOne' || one.member === 'Read' ? one.strings(2) : []
          // The older `Read` wraps it once more.
          const value = one.member === 'Read' ? new Laid().signature('v') : new Laid()
          const found = space === spaceOf(key) ? valueOf(key, value) : undefined
          if (found !== undefined) {
            send(RETURN, { ...answered, signature: 'v' }, found)
            continue
          }
          send(
            ERROR,
            { ...answered, error: 'org.freedesktop.DBus.Error.UnknownMethod', signature: 's' },
            new Laid().string('Not in this portal'),
          )
        }
      }
    })
  })
  const changed = (key: string) => {
    const body = valueOf(key, new Laid().string(spaceOf(key)).string(key))
    if (body !== undefined) send(SIGNAL, { path: PATH, interface: SETTINGS, member: 'SettingChanged', signature: 'ssv' }, body)
  }
  return {
    env: { DBUS_SESSION_BUS_ADDRESS: address },
    say: (next) => {
      now = numberOf(next)
      changed(SCHEME)
    },
    colour: (next) => {
      chosen = next
      changed(ACCENT)
    },
    animate: (on) => {
      animates = on
      changed(ANIMATES)
    },
    blink: (time) => {
      blinks = time !== false
      if (time !== false) blinkTime = time
      changed(BLINKS)
      changed(BLINK_TIME)
    },
    close: () => {
      line.destroy()
      bus.removeAllListeners('exit')
      bus.kill()
    },
  }
}
