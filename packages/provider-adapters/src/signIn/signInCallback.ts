/*
 * Where a sign-in's page sends the browser back to, for an agent that listens for it on its own computer's loopback
 * (Antigravity's server, Codex's browser way): read from the page's own address, by both ends of a sign-in on a worker.
 * The browser is on the person's computer and the agent on the worker, so the window's main process listens in the agent's
 * place and the worker hands its agent that one request (apps/host/src/setup/signInCallback.ts). It carries the sign-in's
 * code: each end takes only what `callbackIn` says is this sign-in's.
 */

/** Where one sign-in comes back to: its `redirect_uri`, on loopback, and the `state` it must bring. */
export interface SignInCallback {
  /** The loopback address to listen on, or to ask. */
  readonly address: '127.0.0.1' | '::1'
  readonly port: number
  /** As the browser is sent there: `http://127.0.0.1:54761`. */
  readonly origin: string
  readonly path: string
  readonly state: string
}

/** By name, in a map: an object would also answer to a host named as one of its own (`constructor`). */
const LOOPBACK: ReadonlyMap<string, SignInCallback['address']> = new Map([
  ['127.0.0.1', '127.0.0.1'],
  ['localhost', '127.0.0.1'],
  ['[::1]', '::1'],
])
/** The longest address taken: a code, a state and the scopes granted are well under it. */
const LONGEST = 4_096

const read = (address: string) => (URL.canParse(address) ? new URL(address) : null)
/** The one value `name` has; none where it is missing, empty or said twice. */
const only = (url: URL, name: string) => {
  const values = url.searchParams.getAll(name)
  return values.length === 1 && values[0] !== '' ? values[0] : undefined
}

/** Where the page at `link` comes back to on loopback; null where it comes back elsewhere, or doesn't say with what state. */
export const callbackOf = (link: string): SignInCallback | null => {
  const page = read(link)
  if (page === null || page.protocol !== 'https:') return null
  const state = only(page, 'state')
  const back = read(only(page, 'redirect_uri') ?? '')
  const address = back === null ? undefined : LOOPBACK.get(back.hostname)
  if (state === undefined || back === null || address === undefined || back.protocol !== 'http:') return null
  const port = Number(back.port)
  if (port === 0 || back.username !== '' || back.password !== '') return null
  return { address, port, origin: back.origin, path: back.pathname, state }
}

/**
 * The path and query of this sign-in's own callback, from a request's (`/?code=…`) or from the whole address a browser
 * ended on; null for anything else: another host, port or path, or another sign-in's state.
 */
export const callbackIn = (expected: SignInCallback, asked: string): string | null => {
  const given = asked.trim()
  if (given.length > LONGEST) return null
  // Some browsers copy an address without its `http://`.
  const url = read(given.startsWith('/') ? `${expected.origin}${given}` : /^https?:/iu.test(given) ? given : `http://${given}`)
  if (url === null || url.origin !== expected.origin || url.username !== '' || url.password !== '') return null
  return url.pathname === expected.path && only(url, 'state') === expected.state ? `${url.pathname}${url.search}` : null
}
