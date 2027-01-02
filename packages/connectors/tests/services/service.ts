import type { Fetch } from '../../src/http/http'
import { type Answer, type Sent, stubFetch } from '../stub'

/*
 * A small service of each product behind its adapter, for the contracts
 * (contract.adapters.test.ts): it holds what the calls make and change, and
 * answers in the shapes of the product's own reference, trimmed to what the
 * adapters read. It knows only what the contracts ask.
 */

/** What answers a method and a path under the service's API: the path's parts by its pattern, and the request. */
export type Handler = (parts: ReadonlyArray<string>, sent: Sent) => Answer

/** A path as a pattern, `*` for each part of one. A query is left out of it. */
export type Handled = readonly [method: string, path: string, answer: Handler]

export interface Service {
  readonly fetch: Fetch
  readonly apiUrl: string
  readonly webUrl: string
  /** What CI or another person does there, by the names the contracts call it by, with the name or number it is of. */
  readonly does: Readonly<Record<string, (of: string) => void>>
  /** What it was asked and has no answer to: a call the service lacks, as the product wouldn't. */
  readonly missed: ReadonlyArray<string>
}

export const NOT_THERE: Answer = { status: 404, json: { message: 'Not Found' } }

/** An answer of JSON, or that it isn't there. */
export const said = (json: unknown, status = 200): Answer => (json === undefined || json === null ? NOT_THERE : { status, json })

export const field = (sent: Sent, name: string): unknown =>
  typeof sent.body === 'object' && sent.body !== null ? Reflect.get(sent.body, name) : undefined

export const textOf = (sent: Sent, name: string): string => {
  const value = field(sent, name)
  return typeof value === 'string' ? value : ''
}

/** A commit's sha of forty digits, by what it is of. */
export const shaOf = (of: string): string => Buffer.from(of).toString('hex').padEnd(40, '0').slice(0, 40)

/** A service at an address, each path under it unless it is an address itself. Nothing is sent to it. */
export const serving = (at: Pick<Service, 'apiUrl' | 'webUrl'>, handled: ReadonlyArray<Handled>, does: Service['does'] = {}): Service => {
  const missed: Array<string> = []
  const miss = ({ method, url }: Sent) => {
    missed.push(`${method} ${url}`)
    return NOT_THERE
  }
  const { fetch } = stubFetch([
    ...handled.map(([method, path, answer]) => {
      const pattern = (path.startsWith('https:') ? path : `${at.apiUrl}${path}`)
        .split('*')
        .map((part) => part.replaceAll(/[.?+()[\]\\^$|]/g, String.raw`\$&`))
        .join('([^/?]+)')
      const url = new RegExp(`^${pattern}(?:\\?.*)?$`)
      return [method, url, (sent: Sent) => answer((url.exec(sent.url) ?? []).slice(1).map(decodeURIComponent), sent)] as const
    }),
    ...['GET', 'POST', 'PUT', 'PATCH', 'DELETE'].map((method) => [method, /^/, miss] as const),
  ])
  return { ...at, fetch, does, missed }
}
