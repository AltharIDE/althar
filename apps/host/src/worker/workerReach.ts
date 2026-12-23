import { connect } from 'node:net'
import { networkInterfaces, type NetworkInterfaceInfo } from 'node:os'
import { connect as connectTls } from 'node:tls'

/*
 * Whether a worker can reach its workspace, from the worker: a worker calls its workspace, never the other way round, on the
 * addresses the workspace gave it (its LAN addresses, Tailscale's, its name on the network), so only the worker can say
 * which of them it reaches. Each is tried at once as the worker's own connection is made, where it has its enrollment:
 * TCP, then TLS trusting only its workspace's authority and showing its own certificate, then the workspace's first HTTP/2
 * settings, which it sends only once it has taken the worker. So an answer is the workspace taking this worker, never only
 * a port open: something else at that address (another network's computer at the same private address, say) is said
 * apart, and so is the workspace refusing this worker. Where it has no enrollment yet, as a code's `join` before it joins,
 * a plain TCP connection. What came back is said by kind; beside it, the worker's own network and whether it is on
 * Tailscale, which is most often what decides it. The window's SSH setup runs it as the worker's `reach` command when the worker doesn't
 * connect, and a code's `join` says it where no address answers.
 */

/**
 * What an address gave back: it answered (its workspace took this worker); nothing did; the computer there refused; no way
 * there; the name is unknown here; something there that isn't its workspace (`not-home`); its workspace, refusing this worker
 * (`rejected`); or it couldn't be tried.
 */
export type ReachResult = 'answered' | 'no-answer' | 'refused' | 'no-route' | 'no-name' | 'not-home' | 'rejected' | 'failed'

export interface Tried {
  /** `host:port`, an IPv6 host in brackets. */
  readonly address: string
  readonly result: ReachResult
  /** What TLS said, where the workspace refused this worker or something else answered: its own words. */
  readonly detail?: string
}

/** This worker's own network: its addresses, IPv4 first, and whether it is on Tailscale. */
export interface OwnNetwork {
  readonly addresses: ReadonlyArray<string>
  readonly tailscale: boolean
}

/** Connects to `host:port` and lets go, or fails with the system's error; `timeout` milliseconds at most. */
export type Dial = (host: string, port: number, timeout: number) => Promise<void>

/** How long one address may take to answer: a workspace on the same network answers within milliseconds. */
export const REACH_TIMEOUT = 5_000

const NAME = new Set(['ENOTFOUND', 'EAI_AGAIN', 'EAI_NONAME', 'EAI_NODATA', 'EAI_FAIL'])
const ROUTE = new Set(['EHOSTUNREACH', 'ENETUNREACH', 'EADDRNOTAVAIL', 'EHOSTDOWN', 'ENETDOWN'])
const SILENT = new Set(['ETIMEDOUT', 'ESOCKETTIMEDOUT'])

/** How far a connection got before it failed: TCP, TLS, or the workspace's first HTTP/2 settings. */
export type ReachStage = 'tcp' | 'tls' | 'h2'

/** TLS's own codes for a certificate the worker doesn't trust: what answered isn't its workspace. */
const NOT_IN_WORKSPACE =
  /CERT|SELF_SIGNED|SIGNATURE|ALTNAME|UNABLE_TO_(GET|VERIFY)|ERR_SSL_WRONG_VERSION_NUMBER|ERR_SSL_PACKET_LENGTH_TOO_LONG/u

/** What a failed connection means, by how far it got and the system's code for it. */
export const resultOf = (error: unknown): ReachResult => {
  const code = typeof error === 'object' && error !== null && 'code' in error && typeof error.code === 'string' ? error.code : ''
  const stage = typeof error === 'object' && error !== null && 'stage' in error ? (error.stage as ReachStage) : 'tcp'
  // Connected, then nothing that spoke TLS as its workspace does, or a certificate not its workspace's: something else is there.
  // An alert is the server's own word on this worker's certificate: its workspace, refusing it.
  if (stage === 'tls')
    return !code.includes('ALERT') && (NOT_IN_WORKSPACE.test(code) || code === 'ETIMEDOUT' || code === '') ? 'not-home' : 'rejected'
  // Its home's TLS, then its connection ended before the workspace's settings: it didn't take this worker's certificate.
  if (stage === 'h2') return 'rejected'
  if (code === 'ECONNREFUSED') return 'refused'
  if (SILENT.has(code)) return 'no-answer'
  if (ROUTE.has(code)) return 'no-route'
  if (NAME.has(code)) return 'no-name'
  return 'failed'
}

/** A plain TCP connection, ended as soon as it is made; one that hears nothing for `timeout` fails as ETIMEDOUT. */
export const tcpDial: Dial = (host, port, timeout) =>
  new Promise<void>((resolve, reject) => {
    const socket = connect({ host, port })
    socket.setTimeout(timeout, () => socket.destroy(Object.assign(new Error('timed out'), { code: 'ETIMEDOUT' })))
    socket.once('connect', () => {
      socket.destroy()
      resolve()
    })
    socket.once('error', reject)
  })

/** `host:port` as the workspace gives it, an IPv6 host in brackets; undefined where it isn't one. */
export const addressParts = (address: string): { readonly host: string; readonly port: number } | undefined => {
  const at = address.lastIndexOf(':')
  if (at <= 0) return undefined
  const port = Number(address.slice(at + 1))
  const host = address.slice(0, at).replace(/^\[(.*)\]$/u, '$1')
  if (!Number.isInteger(port) || port < 1 || port > 65_535 || host === '') return undefined
  return { host, port }
}

/** What a worker shows its workspace, as its enrollment keeps it: the workspace's authority, its own certificate and key, the workspace's name. */
export interface WorkerIdentity {
  readonly ca: string
  readonly cert: string
  readonly key: string
  readonly serverName: string
}

/** The HTTP/2 client preface and an empty SETTINGS frame: what a client says first on a gRPC connection. */
const H2_HELLO = Buffer.concat([Buffer.from('PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n'), Buffer.from([0, 0, 0, 4, 0, 0, 0, 0, 0])])

const staged = (error: unknown, stage: ReachStage) => Object.assign(error instanceof Error ? error : new Error(String(error)), { stage })

/**
 * The worker's own connection, as far as its workspace taking it: TCP, TLS trusting only its workspace's authority and showing its
 * certificate, then the workspace's first HTTP/2 frame, which a gRPC server sends only once the handshake took the worker.
 * Fails saying how far it got (`stage`), with the system's or TLS's code.
 */
export const workspaceDial =
  (identity: WorkerIdentity): Dial =>
  (host, port, timeout) =>
    new Promise<void>((resolve, reject) => {
      let stage: ReachStage = 'tcp'
      const socket = connectTls({
        host,
        port,
        ca: identity.ca,
        cert: identity.cert,
        key: identity.key,
        servername: identity.serverName,
        ALPNProtocols: ['h2'],
      })
      const fail = (error: unknown) => {
        socket.destroy()
        reject(staged(error, stage))
      }
      socket.setTimeout(timeout, () => fail(Object.assign(new Error('timed out'), { code: 'ETIMEDOUT' })))
      socket.once('connect', () => {
        stage = 'tls'
      })
      socket.once('secureConnect', () => {
        stage = 'h2'
        socket.write(H2_HELLO)
      })
      socket.once('data', () => {
        socket.destroy()
        resolve()
      })
      socket.once('error', fail)
      socket.once('close', () => fail(Object.assign(new Error('The connection closed.'), { code: stage === 'h2' ? 'ECONNRESET' : '' })))
    })

/** Each address tried at once, in the order given, and what each gave back. */
export const reachWorkspace = (
  addresses: ReadonlyArray<string>,
  { dial = tcpDial, timeout = REACH_TIMEOUT }: { dial?: Dial; timeout?: number } = {},
): Promise<ReadonlyArray<Tried>> =>
  Promise.all(
    addresses.map(async (address): Promise<Tried> => {
      const parts = addressParts(address)
      if (parts === undefined) return { address, result: 'failed' }
      try {
        await dial(parts.host, parts.port, timeout)
        return { address, result: 'answered' }
      } catch (error) {
        const result = resultOf(error)
        const code = typeof error === 'object' && error !== null && 'code' in error && typeof error.code === 'string' ? error.code : ''
        return {
          address,
          result,
          ...((result === 'rejected' || result === 'not-home') && code !== '' ? { detail: code.slice(0, 120) } : {}),
        }
      }
    }),
  )

/** Tailscale's own range, 100.64.0.0/10: an address there is a tailnet's. */
export const inTailnet = (address: string) => {
  const parts = address.split('.').map(Number)
  return parts.length === 4 && parts[0] === 100 && (parts[1] ?? 0) >= 64 && (parts[1] ?? 0) <= 127
}

/** This computer's addresses another could reach it at, IPv4 then global IPv6, and whether one is Tailscale's. */
export const ownNetwork = (interfaces: NodeJS.Dict<NetworkInterfaceInfo[]> = networkInterfaces()): OwnNetwork => {
  const v4: string[] = []
  const v6: string[] = []
  let tailscale = false
  for (const [name, list] of Object.entries(interfaces)) {
    for (const one of list ?? []) {
      if (one.internal) continue
      if (one.family === 'IPv4') {
        v4.push(one.address)
        if (inTailnet(one.address)) tailscale = true
      } else if (one.scopeid === 0 && !one.address.toLowerCase().startsWith('fe80')) v6.push(one.address)
    }
    if (name.startsWith('tailscale') && (list ?? []).some((one) => !one.internal)) tailscale = true
  }
  return { addresses: [...new Set([...v4, ...v6])], tailscale }
}

const WORDS: Record<ReachResult, (address: string) => string> = {
  answered: (address) => `${address} answered`,
  'no-answer': (address) => `${address} didn’t answer`,
  refused: (address) => `${address} refused the connection`,
  'no-route': (address) => `${address} isn’t reachable from here`,
  'no-name': (address) => `${addressParts(address)?.host ?? address} isn’t a name here`,
  'not-home': (address) => `something other than the workspace answered at ${address}`,
  rejected: (address) => `the workspace at ${address} didn’t take this worker`,
  failed: (address) => `${address} couldn’t be tried`,
}

const listed = (words: ReadonlyArray<string>) =>
  words.length <= 1 ? (words[0] ?? '') : `${words.slice(0, -1).join(', ')} and ${words.at(-1)}`

/**
 * Why a worker can't reach its workspace and what to do, in a few sentences: each address and what it gave back; this
 * computer's network; and the way through that fits, Tailscale or the workspace's network, or the workspace itself where it
 * refused.
 */
export const unreachableWords = (tried: ReadonlyArray<Tried>, own: OwnNetwork): string => {
  const results = `Can’t reach the workspace: ${listed(tried.map(({ address, result }) => WORDS[result](address)))}.`
  const plain = own.addresses.filter((address) => !inTailnet(address))
  const where =
    plain.length === 0
      ? `This machine has no network address${own.tailscale ? ' but Tailscale’s' : ''}.`
      : `This machine is on ${listed(plain.slice(0, 2))}${own.tailscale ? ', and on Tailscale' : ', and isn’t on Tailscale'}.`
  const workspaceOnTailscale = tried.some(({ address }) => inTailnet(addressParts(address)?.host ?? ''))
  const refused = tried.some(({ result }) => result === 'refused')
  const rejected = tried.some(({ result }) => result === 'rejected')
  const todo = rejected
    ? 'The workspace didn’t take this worker’s certificate: remove it in Settings › Computers, then add it again.'
    : refused
      ? 'The workspace’s computer is there but Althar isn’t taking workers on it: check Althar is running there, then run the line Settings › Computers shows now.'
      : own.tailscale && workspaceOnTailscale
        ? 'Both are on Tailscale: check they’re signed in to the same tailnet, and that the workspace’s firewall lets Althar take connections, then run the line Settings › Computers shows now.'
        : own.tailscale
          ? 'Run Tailscale on the workspace too, or put this machine on the workspace’s network, then run the line Settings › Computers shows now.'
          : workspaceOnTailscale
            ? 'Run Tailscale on this machine, signed in to the workspace’s tailnet, or put it on the workspace’s network, then run the line Settings › Computers shows now.'
            : 'Run Tailscale on both, or put this machine on the workspace’s network, then run the line Settings › Computers shows now.'
  return `${results} ${where} ${todo}`
}

/**
 * Why a worker that joined can't connect, and what to do: its workspace took it at its enrollment port, but not at its worker
 * port, as a firewall that lets one through and not the other does. Its service keeps trying.
 */
export const joinedWords = (tried: ReadonlyArray<Tried>, own: OwnNetwork): string => {
  const results = `Joined the workspace, but can’t connect to it: ${listed(tried.map(({ address, result }) => WORDS[result](address)))}.`
  const rejected = tried.some(({ result }) => result === 'rejected')
  const todo = rejected
    ? 'The workspace didn’t take this worker’s certificate: remove it in Settings › Computers, then add it again.'
    : `Let Althar take incoming connections on port ${addressParts(tried[0]?.address ?? '')?.port ?? 6770} in the workspace’s firewall${own.tailscale ? '' : ', or run Tailscale on both'}. The worker keeps trying, and connects by itself once it can; where the workspace’s network changed since, run the line Settings › Computers shows now.`
  return `${results} ${todo}`
}
