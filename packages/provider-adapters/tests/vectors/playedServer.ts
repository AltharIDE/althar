import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer, type Socket } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createSecureContext, TLSSocket } from 'node:tls'

/*
 * One server that plays recorded answers to a client, and keeps the raw requests it makes. It is the proxy the client is
 * told of too: it answers for any address asked of it, with a certificate of an authority made for the test, so a client
 * can be asked for the real address and never reaches it.
 */

/** An answer, as its bytes. */
export interface Played {
  /** The whole of it, its head too. */
  readonly bytes: string | Uint8Array
  /** How many bytes it is sent at a time; all at once where it isn't said. */
  readonly by?: number
  /** What becomes of the connection after it: kept, ended, cut off, or left with nothing more said. */
  readonly after?: 'keep' | 'end' | 'cut'
}

/** An answer of a status, with its headers and body, and how long the body is said. */
export const answer = (status: number, body = '', headers: Record<string, string> = {}): string =>
  [
    `HTTP/1.1 ${status} Said`,
    ...Object.entries({ 'content-type': 'application/json', 'content-length': String(Buffer.byteLength(body)), ...headers }).map(
      ([name, value]) => `${name}: ${value}`,
    ),
    '',
    body,
  ].join('\r\n')

/** An answer whose body comes in chunks, each sent as it is given. */
export const chunked = (pieces: ReadonlyArray<string>, { whole = true, type = 'text/event-stream' } = {}): string =>
  `HTTP/1.1 200 OK\r\ncontent-type: ${type}\r\ntransfer-encoding: chunked\r\n\r\n` +
  pieces.map((piece) => `${Buffer.byteLength(piece).toString(16)}\r\n${piece}\r\n`).join('') +
  (whole ? '0\r\n\r\n' : '')

/** What a client asked: where, and its request as it came. */
export interface Heard {
  /** The host its proxy was asked for; null for a request made with no tunnel. */
  readonly through: string | null
  readonly line: string
  /** Its headers, by name, but for how its answer may be packed, which only one of the clients can unpack. */
  readonly headers: ReadonlyArray<string>
  readonly body: string
}

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))

/** The authority, and a certificate of it for each of these hosts. */
const certificates = (folder: string, hosts: ReadonlyArray<string>) => {
  const at = (name: string) => join(folder, name)
  const openssl = (...args: ReadonlyArray<string>) => execFileSync('openssl', args, { stdio: 'pipe' })
  const key = (name: string) => ['-newkey', 'rsa:2048', '-nodes', '-keyout', at(`${name}.key`)]
  openssl('req', '-x509', ...key('ca'), '-out', at('ca.pem'), '-days', '2', '-subj', '/CN=Made up for a test')
  openssl('req', ...key('own'), '-out', at('own.csr'), '-subj', '/CN=played')
  writeFileSync(at('own.ext'), `subjectAltName=${hosts.map((host) => `DNS:${host}`).join(',')}\nbasicConstraints=CA:FALSE\n`)
  const by = ['-CA', at('ca.pem'), '-CAkey', at('ca.key'), '-CAcreateserial']
  openssl('x509', '-req', '-in', at('own.csr'), ...by, '-out', at('own.pem'), '-days', '2', '-extfile', at('own.ext'))
  return { authority: at('ca.pem'), context: createSecureContext({ key: readFileSync(at('own.key')), cert: readFileSync(at('own.pem')) }) }
}

/** Reads a request off a connection: its head, then as much of a body as it says, or its chunks. */
const requests = async function* (socket: Socket) {
  let said = Buffer.alloc(0)
  const more = socket.iterator({ destroyOnReturn: false }) as AsyncIterableIterator<Buffer>
  const grown = async () => {
    const next = await more.next().catch(() => ({ done: true, value: undefined }) as const)
    if (next.done === true) return false
    said = Buffer.concat([said, next.value])
    return true
  }
  for (;;) {
    let end = said.indexOf('\r\n\r\n')
    while (end < 0) {
      if (!(await grown())) return
      end = said.indexOf('\r\n\r\n')
    }
    const [line = '', ...headers] = said.subarray(0, end).toString('latin1').split('\r\n')
    said = said.subarray(end + 4)
    const value = (name: string) =>
      headers
        .find((header) => header.toLowerCase().startsWith(`${name}:`))
        ?.slice(name.length + 1)
        .trim()
    let length = Number(value('content-length') ?? 0)
    if (value('transfer-encoding') === 'chunked') {
      while (!said.includes('0\r\n\r\n')) if (!(await grown())) return
      length = said.indexOf('0\r\n\r\n') + 5
    }
    while (said.length < length) if (!(await grown())) return
    const body = said.subarray(0, length).toString('utf8')
    said = said.subarray(length)
    yield { line, headers, body, rest: () => said }
  }
}

export interface PlayedServer {
  readonly port: number
  /** What a client is given to come to it: the proxy, with who the person is to it, and the authority it trusts. */
  readonly env: Record<string, string>
  /** What it plays next, in order, one a request; one asked for past them is held with no answer. */
  readonly play: (...answers: ReadonlyArray<Played>) => void
  /** What it has been asked since it was last asked this. */
  readonly heard: () => ReadonlyArray<Heard>
  readonly close: () => Promise<void>
}

export const playedServer = async (hosts: ReadonlyArray<string>): Promise<PlayedServer> => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-played-'))
  const { authority, context } = certificates(folder, hosts)
  let queue: Array<Played> = []
  let heard: Array<Heard> = []
  const open = new Set<Socket>()

  const plays = async (socket: Socket, { bytes, by, after = 'keep' }: Played) => {
    const all = typeof bytes === 'string' ? Buffer.from(bytes) : Buffer.from(bytes)
    const step = by ?? Math.max(1, all.length)
    for (let at = 0; at < all.length && !socket.destroyed; at += step) {
      await new Promise((resolve) => socket.write(all.subarray(at, at + step), resolve))
      // Each piece is read on its own.
      if (by !== undefined) await new Promise(setImmediate)
    }
    if (after === 'end') socket.end()
    if (after === 'cut') {
      await wait(30)
      socket.destroy()
    }
  }

  const serve = async (socket: Socket, through: string | null): Promise<void> => {
    open.add(socket)
    socket.on('error', () => {}).once('close', () => open.delete(socket))
    socket.setNoDelay?.(true)
    for await (const { line, headers, body } of requests(socket)) {
      const [, tunnel] = /^CONNECT (\S+) /.exec(line) ?? []
      const plain = (header: string) => header.replace(/^[^:]+/, (name) => name.toLowerCase())
      const kept = headers.map(plain).filter((header) => !header.startsWith('accept-encoding:'))
      if (tunnel !== undefined) {
        const who = kept.filter((header) => header.startsWith('proxy-authorization:'))
        heard.push({ through: null, line, headers: who, body })
        socket.write('HTTP/1.1 200 Connection established\r\n\r\n')
        return serve(new TLSSocket(socket, { isServer: true, secureContext: context }), tunnel)
      }
      heard.push({ through, line, headers: kept.toSorted(), body })
      const next = queue.shift()
      if (next !== undefined) await plays(socket, next)
    }
  }

  const server = createServer((socket) => void serve(socket, null))
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  const address = server.address()
  const port = typeof address === 'object' && address !== null ? address.port : 0
  const proxy = `http://someone:made%20up@127.0.0.1:${port}`
  return {
    port,
    env: { HTTPS_PROXY: proxy, HTTP_PROXY: proxy, SSL_CERT_FILE: authority },
    play: (...answers) => (queue = [...answers]),
    heard: () => {
      const all = heard
      heard = []
      return all
    },
    close: async () => {
      for (const socket of open) socket.destroy()
      await new Promise((resolve) => server.close(resolve))
      rmSync(folder, { recursive: true, force: true })
    },
  }
}
