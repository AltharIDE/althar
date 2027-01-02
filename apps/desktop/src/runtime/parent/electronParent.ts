import type { Fetch } from '@althar/connectors'
import { emitterPort } from '@althar/contracts'

import { type AppNet, appFetchOf } from '../appFetch'
import type { Parent } from './parent'

type Port = Parameters<typeof emitterPort>[0]

/** Electron's end of a utility process's channel to the main process (`process.parentPort`). */
export interface ParentPort {
  on(event: 'message', listener: (message: { readonly data: unknown; readonly ports: ReadonlyArray<Port> }) => void): void
  postMessage(message: unknown): void
}

/** Electron's own network, loaded as it is first called: only Electron's Node has the module. */
const electronNet = (): Promise<AppNet> => import('electron').then(({ net }) => net)

/**
 * Electron's main process, as the runtime has always had it: what main says comes over the parent port as structured
 * clones, and each client's MessagePort with the `connect` that hands it over, `role: 'internal'` for main's own. Code
 * hosts and trackers are called over Electron's network, Chromium's, which trusts the system's certificates and follows
 * its proxy (appFetch.ts).
 */
export const electronParent = (port: ParentPort, net: () => Promise<AppNet> = electronNet): Parent => {
  let fetching: Promise<Fetch> | undefined
  return {
    post: (message) => port.postMessage(message),
    listen: ({ said, client }) =>
      port.on('message', (message) => {
        const data = message.data as { readonly type?: unknown; readonly role?: unknown } | null
        const handed = message.ports[0]
        if (data?.type === 'connect' && handed !== undefined)
          return client({ port: emitterPort(handed), role: data.role === 'internal' ? 'internal' : 'window' })
        said(message.data)
      }),
    fetch: async (input, init) => (await (fetching ??= net().then(appFetchOf)))(input, init),
  }
}
