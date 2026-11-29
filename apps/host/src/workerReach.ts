import { connect } from 'node:net'
import { networkInterfaces, type NetworkInterfaceInfo } from 'node:os'

/*
 * Whether a worker can reach its home, from the worker: a worker calls its home, never the other way round, on the
 * addresses the home gave it (its LAN addresses, Tailscale's, its name on the network), so only the worker can say
 * which of them it reaches. Each is tried at once with a plain TCP connection, as far as the home's port answering,
 * and what came back is said by kind; beside it, the worker's own network and whether it is on Tailscale, which is
 * most often what decides it. The window's SSH setup runs it as the worker's `reach` command when the worker doesn't
 * connect, and a code's `join` says it where no address answers.
 */

/** What an address gave back: it answered; nothing did; the computer there refused; no way there; the name is unknown here. */
export type ReachResult = 'answered' | 'no-answer' | 'refused' | 'no-route' | 'no-name' | 'failed'

export interface Tried {
  /** `host:port`, an IPv6 host in brackets. */
  readonly address: string
  readonly result: ReachResult
}

/** This worker's own network: its addresses, IPv4 first, and whether it is on Tailscale. */
export interface OwnNetwork {
  readonly addresses: ReadonlyArray<string>
  readonly tailscale: boolean
}

/** Connects to `host:port` and lets go, or fails with the system's error; `timeout` milliseconds at most. */
export type Dial = (host: string, port: number, timeout: number) => Promise<void>

/** How long one address may take to answer: a home on the same network answers within milliseconds. */
export const REACH_TIMEOUT = 5_000

const NAME = new Set(['ENOTFOUND', 'EAI_AGAIN', 'EAI_NONAME', 'EAI_NODATA', 'EAI_FAIL'])
const ROUTE = new Set(['EHOSTUNREACH', 'ENETUNREACH', 'EADDRNOTAVAIL', 'EHOSTDOWN', 'ENETDOWN'])
const SILENT = new Set(['ETIMEDOUT', 'ESOCKETTIMEDOUT'])

/** What a failed connection means, by the system's code for it. */
export const resultOf = (error: unknown): ReachResult => {
  const code = typeof error === 'object' && error !== null && 'code' in error && typeof error.code === 'string' ? error.code : ''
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

/** `host:port` as the home gives it, an IPv6 host in brackets; undefined where it isn't one. */
export const addressParts = (address: string): { readonly host: string; readonly port: number } | undefined => {
  const at = address.lastIndexOf(':')
  if (at <= 0) return undefined
  const port = Number(address.slice(at + 1))
  const host = address.slice(0, at).replace(/^\[(.*)\]$/u, '$1')
  if (!Number.isInteger(port) || port < 1 || port > 65_535 || host === '') return undefined
  return { host, port }
}

/** Each address tried at once, in the order given, and what each gave back. */
export const reachHome = (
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
        return { address, result: resultOf(error) }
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
  failed: (address) => `${address} couldn’t be tried`,
}

const listed = (words: ReadonlyArray<string>) =>
  words.length <= 1 ? (words[0] ?? '') : `${words.slice(0, -1).join(', ')} and ${words.at(-1)}`

/**
 * Why a worker can't reach its home and what to do, in a few sentences: each address and what it gave back; this
 * computer's network; and the way through that fits, Tailscale or the home's network, or the home itself where it
 * refused.
 */
export const unreachableWords = (tried: ReadonlyArray<Tried>, own: OwnNetwork): string => {
  const results = `Can’t reach the home: ${listed(tried.map(({ address, result }) => WORDS[result](address)))}.`
  const plain = own.addresses.filter((address) => !inTailnet(address))
  const where =
    plain.length === 0
      ? `This machine has no network address${own.tailscale ? ' but Tailscale’s' : ''}.`
      : `This machine is on ${listed(plain.slice(0, 2))}${own.tailscale ? ', and on Tailscale' : ', and isn’t on Tailscale'}.`
  const homeOnTailscale = tried.some(({ address }) => inTailnet(addressParts(address)?.host ?? ''))
  const refused = tried.some(({ result }) => result === 'refused')
  const todo = refused
    ? 'The home’s computer is there but Althar isn’t taking workers on it: check Althar is running there, then run this line again.'
    : own.tailscale && homeOnTailscale
      ? 'Both are on Tailscale: check they’re signed in to the same tailnet, and that the home’s firewall lets Althar take connections, then run this line again.'
      : own.tailscale
        ? 'Run Tailscale on the home too, or put this machine on the home’s network, then run this line again.'
        : homeOnTailscale
          ? 'Run Tailscale on this machine, signed in to the home’s tailnet, or put it on the home’s network, then run this line again.'
          : 'Run Tailscale on both, or put this machine on the home’s network, then run this line again.'
  return `${results} ${where} ${todo}`
}
