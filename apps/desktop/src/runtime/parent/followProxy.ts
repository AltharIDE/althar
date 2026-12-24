import * as http from 'node:http'

/** The proxy the native app found in the system's settings, as it says it: each a URL, or none, and the hosts that go direct. */
interface Said {
  readonly http: string | null
  readonly https: string | null
  readonly bypass: string
}

const saidIn = (message: unknown): Said | undefined => {
  if (typeof message !== 'object' || message === null || (message as { type?: unknown }).type !== 'proxy') return undefined
  const { http, https, bypass } = message as { readonly http?: unknown; readonly https?: unknown; readonly bypass?: unknown }
  const url = (said: unknown) => (typeof said === 'string' ? said : null)
  return { http: url(http), https: url(https), bypass: typeof bypass === 'string' ? bypass : '' }
}

/** Node's own way to change its proxy, by name off the module: Node 22, which runs the app from its sources too, has none. */
const setGlobalProxy = (http as Partial<typeof http>).setGlobalProxyFromEnv

/**
 * Has Node's own network go by the proxy the app says as the system's settings change, as a laptop's do between the office and
 * home: Node reads the one it is started with once. Gives whether a message was that. `follows` is whether Node was started
 * following one, else it goes direct until a proxy is said. A Node that can't change it goes on by the one it was started with.
 */
export const followProxy = (follows = process.execArgv.includes('--use-env-proxy'), set = setGlobalProxy) => {
  let following = follows
  return (message: unknown): boolean => {
    const said = saidIn(message)
    if (said === undefined) return false
    if (set === undefined) return true
    if (said.http !== null || said.https !== null) {
      following = true
      set({
        ...(said.http === null ? {} : { http_proxy: said.http }),
        ...(said.https === null ? {} : { https_proxy: said.https }),
        no_proxy: said.bypass,
      })
    } else if (following) {
      following = false
      // Node takes none named as nothing to change: one that everything passes over is none.
      set({ http_proxy: 'http://127.0.0.1:9', https_proxy: 'http://127.0.0.1:9', no_proxy: '*' })
    }
    return true
  }
}
