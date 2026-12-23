import { createPublicKey, generateKeyPairSync, type KeyObject, randomBytes, sign, verify } from 'node:crypto'
import {
  connect as http2Connect,
  constants as http2,
  type ClientHttp2Session,
  type ClientHttp2Stream,
  type OutgoingHttpHeaders,
} from 'node:http2'
import { createServer as createTcp, connect as tcpConnect, type Server, type Socket } from 'node:net'
import { createServer as createTls, type TLSSocket } from 'node:tls'

import { readRelayName, relayHomeName, relayWorkerName, relayLinkName, relayPassSigningInput, SignedRelayPass } from '@althar/contracts'
import { Schema } from 'effect'

import { issueCertificate, newKey } from '../src/https/selfSigned'

/*
 * A relay node in one process, for tests (apps/relay/PROTOCOL.md). It
 * terminates links with a certificate from a test authority, and checks each
 * hello as the relay does: the pass's signature over exactly the pass it was
 * sent, against the signing key it trusts; its window; revocations; this
 * node's region; and the proof, against keying material it exports from its
 * own side of the TLS session. Then it speaks HTTP/2 as the client: it opens
 * the control stream, and a CONNECT stream for each phone that connects to
 * its client port, routed by the server name in the phone's ClientHello.
 */

// The protocol's words, as PROTOCOL.md writes them: this relay takes none from the code it tests.
const PREAMBLE = Buffer.from('ALTHAR-LINK/1\n', 'ascii')
const ALPN = 'althar-link/1'
const EXPORTER = 'EXPORTER-althar-relay-link'
const PROOF = 'althar.relay-link.v1\n'

/** A frame: four bytes of big-endian length, then that much JSON. */
const frame = (message: Readonly<Record<string, unknown>>) => {
  const body = Buffer.from(JSON.stringify(message), 'utf8')
  const header = Buffer.alloc(4)
  header.writeUInt32BE(body.length)
  return Buffer.concat([header, body])
}
/** Frames from a stream's chunks, however they're split. */
const frames = () => {
  let held = Buffer.alloc(0)
  return (chunk: Buffer): Array<Record<string, unknown>> => {
    held = Buffer.concat([held, chunk])
    const read: Array<Record<string, unknown>> = []
    while (held.length >= 4 && held.length >= 4 + held.readUInt32BE(0)) {
      const length = held.readUInt32BE(0)
      const message = Schema.decodeUnknownSync(Schema.Record(Schema.String, Schema.Unknown))(
        JSON.parse(held.subarray(4, 4 + length).toString('utf8')),
      )
      read.push(message)
      held = held.subarray(4 + length)
    }
    return read
  }
}

export interface Authority {
  readonly certificate: string
  readonly key: string
}

/** A certificate authority of the test's own, as a self-hosted relay would have. */
export const testAuthority = (): Authority => {
  const { key, publicKey } = newKey()
  return {
    certificate: issueCertificate({
      name: 'Althar relay test authority',
      publicKey,
      use: { kind: 'authority' },
      selfKey: key,
      now: Date.now(),
    }),
    key,
  }
}

export interface PassSigner {
  readonly kid: string
  readonly privateKey: KeyObject
  readonly publicKey: KeyObject
}

/** A pass-signing key, as Althar Cloud holds one, or a self-hosted relay's signer with an id of its own choosing. */
export const passSigner = (kid = `rk_${randomBytes(16).toString('hex')}`): PassSigner => {
  const { privateKey, publicKey } = generateKeyPairSync('ed25519')
  return { kid, privateKey, publicKey }
}

export interface PassFields {
  readonly home: string
  /** The relay key's public half. */
  readonly key: string
  readonly regions: ReadonlyArray<string>
  readonly serial?: string
  /** From now, in ms: when it starts and ends. */
  readonly from?: number
  readonly until?: number
  /** Anything more the cloud put in it: a workspace sends it on, and the signature covers it. */
  readonly more?: Readonly<Record<string, unknown>>
}

const at = (offset: number) => new Date(Date.now() + offset).toISOString()

/** A pass the cloud signed, as the workspace loads it: raw JSON. */
export const signedPass = (signer: PassSigner, fields: PassFields): unknown => {
  const pass = {
    v: 1,
    home: fields.home,
    key: fields.key,
    owner: { kind: 'organization', id: `org_${'5'.repeat(32)}` },
    regions: [...fields.regions],
    serial: fields.serial ?? String(1 + randomBytes(4).readUInt32BE(0)),
    issuedAt: at(fields.from ?? -60_000),
    notBefore: at(fields.from ?? -60_000),
    notAfter: at(fields.until ?? 72 * 60 * 60_000),
    ...fields.more,
  }
  return {
    pass,
    kid: signer.kid,
    sig: sign(null, Buffer.from(relayPassSigningInput(pass), 'utf8'), signer.privateKey).toString('base64url'),
  }
}

const Hello = Schema.Struct({
  type: Schema.Literal('hello'),
  protocols: Schema.Array(Schema.Number),
  pass: Schema.Struct({ pass: Schema.Unknown, kid: Schema.String, sig: Schema.String }),
  proof: Schema.String,
  software: Schema.String,
})

/** The server name in a TLS record holding a ClientHello, read as strictly as a test needs. */
const serverNameOf = (record: Buffer): string | undefined => {
  try {
    if (record.readUInt8(0) !== 22 || record.readUInt8(5) !== 1) return undefined
    let at = 5 + 4 + 2 + 32
    at += 1 + record.readUInt8(at)
    at += 2 + record.readUInt16BE(at)
    at += 1 + record.readUInt8(at)
    const end = at + 2 + record.readUInt16BE(at)
    at += 2
    while (at + 4 <= end) {
      const type = record.readUInt16BE(at)
      const length = record.readUInt16BE(at + 2)
      at += 4
      if (type === 0) return record.subarray(at + 5, at + 5 + record.readUInt16BE(at + 3)).toString('ascii')
      at += length
    }
  } catch {
    // Not a ClientHello: no name.
  }
  return undefined
}

export interface NodeLink {
  readonly home: string
  readonly serial: string
  readonly session: ClientHttp2Session
  /** Messages the workspace sent on the control stream. */
  readonly received: Array<Record<string, unknown>>
  /** PINGs the workspace sent. */
  pings: number
  /** A message to the home on the control stream. */
  send(message: { readonly type: string } & Readonly<Record<string, unknown>>): void
  /** Says draining, as a node going away does, keeping the link open for the phones on it. */
  drain(): void
  /** Opens the control stream, where it was held back. */
  openControl(): void
  close(): void
  readonly closed: Promise<void>
}

export interface RelayNode {
  readonly host: string
  /** Where workspaces link. */
  readonly port: number
  /** Where phones connect. */
  readonly clientPort: number
  readonly node: string
  /** Each hello it read, with what it answered. */
  readonly hellos: Array<{ readonly home: string; readonly serial: string; readonly pass: unknown; readonly answer: string }>
  /** Reasons it refuses the next hellos with, in order (`silence`: it reads the hello and says nothing); once none are left, it welcomes. */
  readonly refusals: Array<string>
  /** The links it welcomed, newest last. */
  readonly links: Array<NodeLink>
  /** The address it says the next phones come from; none, and each phone's own. */
  assert: string | undefined
  /** How the workspace answered each phone's stream. */
  readonly answered: Array<number>
  /** The RST_STREAM code of each phone's stream the workspace reset, as it closed. */
  readonly reset: Array<number>
  close(): Promise<void>
}

export interface RelayNodeOptions {
  readonly domain: string
  readonly region: string
  readonly node: string
  readonly authority: Authority
  readonly signer: Pick<PassSigner, 'kid' | 'publicKey'>
  readonly host?: string
  readonly port?: number
  readonly pingSeconds?: number
  readonly revoked?: { readonly homes?: ReadonlyArray<string>; readonly serials?: ReadonlyArray<string> }
  /** A stream it opens before its control stream, as no relay should. */
  readonly openFirst?: OutgoingHttpHeaders
  /** It opens no control stream at all, as no relay should. */
  readonly withholdControl?: boolean
  /** It opens its control stream only when told (`openControl`), as a slow relay might. */
  readonly holdControl?: boolean
}

const listening = (server: Server, port: number, host: string) =>
  new Promise<number>((resolve, reject) => {
    server.once('error', reject)
    server.listen(port, host, () => {
      server.off('error', reject)
      const address = server.address()
      resolve(address !== null && typeof address === 'object' ? address.port : 0)
    })
  })

export const relayNode = async (options: RelayNodeOptions): Promise<RelayNode> => {
  const host = options.host ?? '127.0.0.1'
  const name = relayLinkName(options.region, options.domain)
  const { key, publicKey } = newKey()
  const certificate = issueCertificate({
    name,
    publicKey,
    use: { kind: 'server', hosts: [name] },
    issuer: options.authority,
    now: Date.now(),
  })
  const hellos: RelayNode['hellos'] = []
  const refusals: Array<string> = []
  const links: Array<NodeLink> = []
  const answered: Array<number> = []
  const reset: Array<number> = []
  const sockets = new Set<Socket>()

  /** What the relay says to a hello: a refusal's reason, or the workspace and pass to welcome. */
  const check = (socket: TLSSocket, given: unknown): { readonly reason: string } | { readonly home: string; readonly serial: string } => {
    const hello = Schema.decodeUnknownOption(Hello)(given)
    if (hello._tag === 'None' || !hello.value.protocols.includes(1)) return { reason: 'protocol' }
    const signed = Schema.decodeUnknownOption(SignedRelayPass)(hello.value.pass)
    if (signed._tag === 'None') return { reason: 'pass' }
    const pass = signed.value.pass
    // Over the pass exactly as it came, every field it has: that is what the cloud signed.
    const input = Buffer.from(relayPassSigningInput(hello.value.pass.pass), 'utf8')
    if (
      hello.value.pass.kid !== options.signer.kid ||
      !verify(null, input, options.signer.publicKey, Buffer.from(hello.value.pass.sig, 'base64url'))
    )
      return { reason: 'pass' }
    const now = Date.now()
    if (now < Date.parse(pass.notBefore) || now >= Date.parse(pass.notAfter)) return { reason: 'expired' }
    if (options.revoked?.homes?.includes(pass.home) === true || options.revoked?.serials?.includes(pass.serial) === true)
      return { reason: 'revoked' }
    if (!pass.regions.includes(options.region)) return { reason: 'region' }
    // With no context, as the relay exports it (Node takes undefined as none, though its types want a buffer): the workspace
    // passes an empty one, which TLS 1.3 makes the same, and this is where that is shown.
    const exporter = socket.exportKeyingMaterial(32, EXPORTER, undefined as unknown as Buffer)
    const homeKey = createPublicKey({ key: { kty: 'OKP', crv: 'Ed25519', x: pass.key }, format: 'jwk' })
    const signedInput = Buffer.concat([Buffer.from(PROOF, 'utf8'), exporter])
    if (!verify(null, signedInput, homeKey, Buffer.from(hello.value.proof, 'base64url'))) return { reason: 'proof' }
    return { home: pass.home, serial: pass.serial }
  }

  const welcome = (socket: TLSSocket, home: string, serial: string) => {
    const session = http2Connect(`https://${name}`, { createConnection: () => socket })
    session.on('error', () => session.destroy())
    const received: Array<Record<string, unknown>> = []
    if (options.openFirst !== undefined) session.request(options.openFirst).on('error', () => undefined)
    let control: ClientHttp2Stream | undefined
    const read = frames()
    const openControl = () => {
      if (control !== undefined) return
      const opened = session.request({ ':method': 'CONNECT', ':authority': 'control.althar-link:0' })
      opened.on('error', () => opened.destroy())
      opened.on('data', (chunk: Buffer) => {
        for (const message of read(chunk)) received.push(message)
      })
      control = opened
    }
    if (options.withholdControl !== true && options.holdControl !== true) openControl()
    const link: NodeLink = {
      home,
      serial,
      session,
      received,
      pings: 0,
      send: (message) => {
        control?.write(frame(message))
      },
      drain: () => {
        control?.write(frame({ type: 'draining' }))
      },
      openControl,
      close: () => {
        session.destroy()
        socket.destroy()
      },
      closed: new Promise<void>((resolve) => {
        if (socket.destroyed) resolve()
        socket.once('close', () => resolve())
      }),
    }
    session.on('ping', () => {
      link.pings++
    })
    links.push(link)
  }

  const linkServer = createTls({ cert: certificate, key, ALPNProtocols: [ALPN], minVersion: 'TLSv1.3' }, (socket) => {
    sockets.add(socket)
    socket.once('close', () => sockets.delete(socket))
    socket.on('error', () => socket.destroy())
    let held = Buffer.alloc(0)
    const onData = (chunk: Buffer) => {
      held = Buffer.concat([held, chunk])
      const preamble = PREAMBLE.length
      if (held.length > preamble + 4 + 65_536) return void socket.destroy()
      if (held.length < preamble + 4) return
      if (!held.subarray(0, preamble).equals(PREAMBLE)) return void socket.destroy()
      const length = held.readUInt32BE(preamble)
      if (held.length < preamble + 4 + length) return
      socket.off('data', onData)
      socket.pause()
      let given: unknown
      let checked: ReturnType<typeof check>
      try {
        given = JSON.parse(held.subarray(preamble + 4, preamble + 4 + length).toString('utf8'))
        checked = check(socket, given)
      } catch {
        checked = { reason: 'protocol' }
      }
      const pass = Schema.decodeUnknownOption(Schema.Struct({ pass: Schema.Unknown }))(given)
      const reason = 'reason' in checked ? checked.reason : refusals.shift()
      hellos.push({
        home: 'home' in checked ? checked.home : '',
        serial: 'serial' in checked ? checked.serial : '',
        pass: pass._tag === 'Some' ? pass.value.pass : undefined,
        answer: reason ?? 'welcome',
      })
      if (reason === 'silence') return
      if (reason !== undefined || !('home' in checked)) return void socket.end(frame({ type: 'refused', reason: reason ?? 'protocol' }))
      const answer = {
        type: 'welcome',
        protocol: 1,
        link: `lnk_${randomBytes(16).toString('hex')}`,
        node: options.node,
        pingSeconds: options.pingSeconds ?? 15,
        // A field from a later relay, which the workspace ignores.
        region: options.region,
      }
      // HTTP/2 only once the welcome is out of the TLS layer, as the workspace does with its hello.
      socket.write(frame(answer), () => welcome(socket, checked.home, checked.serial))
    }
    socket.on('data', onData)
  })
  linkServer.on('tlsClientError', () => undefined)

  const phoneServer = createTcp((phone) => {
    sockets.add(phone)
    phone.once('close', () => sockets.delete(phone))
    phone.on('error', () => phone.destroy())
    let held = Buffer.alloc(0)
    const onData = (chunk: Buffer) => {
      held = Buffer.concat([held, chunk])
      if (held.length > 5 + 16_384) return void phone.destroy()
      if (held.length < 5 || held.length < 5 + held.readUInt16BE(3)) return
      phone.off('data', onData)
      phone.pause()
      const read = readRelayName(serverNameOf(held) ?? '', options.domain)
      const link =
        read?.kind === 'home' && read.region === options.region
          ? links.findLast((one) => one.home === read.home && !one.session.closed)
          : undefined
      if (read?.kind !== 'home' || link === undefined) return void phone.destroy()
      const stream = link.session.request({
        ':method': 'CONNECT',
        // The name the phone asked for, its door's, as the relay passes it on (PROTOCOL.md, section 3.5).
        ':authority': `${(read.door === 'workers' ? relayWorkerName : relayHomeName)(read.home, read.region, options.domain)}:443`,
        'althar-client': relay.assert ?? phone.remoteAddress ?? '',
        'althar-relay-node': options.node,
      })
      // Whose reset it was: the workspace's, where the stream closed while the phone was still there.
      let phoneGone = false
      stream.on('error', () => phone.destroy())
      stream.once('close', () => {
        if (!phoneGone && stream.rstCode !== undefined && stream.rstCode !== http2.NGHTTP2_NO_ERROR) reset.push(stream.rstCode)
        phone.destroy()
      })
      phone.once('close', () => {
        phoneGone = true
        stream.close(http2.NGHTTP2_CANCEL)
      })
      stream.once('response', (headers) => {
        const status = Number(headers[':status'])
        answered.push(status)
        if (status !== 200) return void phone.destroy()
        stream.write(held)
        phone.pipe(stream)
        stream.pipe(phone)
        phone.resume()
      })
    }
    phone.on('data', onData)
  })

  const port = await listening(linkServer, options.port ?? 0, host)
  const clientPort = await listening(phoneServer, 0, host)
  const relay: RelayNode = {
    host,
    port,
    clientPort,
    node: options.node,
    hellos,
    refusals,
    links,
    assert: undefined,
    answered,
    reset,
    close: async () => {
      for (const link of links) link.close()
      for (const socket of sockets) socket.destroy()
      await Promise.all([new Promise((resolve) => linkServer.close(resolve)), new Promise((resolve) => phoneServer.close(resolve))])
    },
  }
  return relay
}

/** A TCP hop that can go silent, as a network that drops a link without closing it: what was open stops carrying anything. */
export const silentHop = async (target: { readonly host: string; readonly port: number }) => {
  const open = new Set<Socket>()
  const all = new Set<Socket>()
  const server = createTcp((near) => {
    const far = tcpConnect(target.port, target.host)
    for (const socket of [near, far]) {
      open.add(socket)
      all.add(socket)
      socket.once('close', () => all.delete(socket))
    }
    for (const [one, other] of [
      [near, far],
      [far, near],
    ] as const) {
      one.on('error', () => other.destroy())
      one.once('close', () => {
        open.delete(one)
        other.destroy()
      })
      one.pipe(other)
    }
  })
  const port = await listening(server, 0, '127.0.0.1')
  return {
    port,
    /** Everything open now stops carrying bytes, both ways, and stays open; what connects after carries as before. */
    silence: () => {
      for (const socket of open) {
        socket.unpipe()
        socket.pause()
      }
      open.clear()
    },
    close: () =>
      new Promise<void>((resolve) => {
        for (const socket of all) socket.destroy()
        server.close(() => resolve())
      }),
  }
}
