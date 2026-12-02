import type { MessagePortMain } from 'electron'
import { workerPreviewTarget } from '@althar/contracts'

import { previewTunnel } from './workerPreview'

/*
 * The tunnels the pages beside the conversations reach runs on workers
 * through (ADR-100): one for each run, a loopback origin of its own on this
 * computer that answers only a request carrying its secret, made the first
 * time a page opens the run and kept while it may be used again, so the page
 * goes back, forward and reloads as on any page. The page loads the tunnel's
 * own address, and its session adds the secret to what the page itself asks
 * of that origin, and to nothing else.
 */

/** Tunnels kept at once; the oldest past this goes, and a page still on it says it didn't answer. */
const KEPT = 8

interface Tunnel {
  /** The run, by its launch's id. */
  readonly run: string
  readonly made: Promise<{ readonly origin: string; readonly host: string; readonly secret: string }>
  readonly controller: AbortController
  /** Once made: the origin's host and the secret it asks for. */
  host: string | null
  secret: string | null
}

/** What a request from a page carries, as its session hears it. */
export interface PageRequest {
  readonly url: string
  readonly resourceType?: string
  /** The address of the frame that asks, where Electron knows it. */
  readonly frameUrl?: string | null
  readonly referrer?: string
}

const hostOf = (address: string | undefined | null) => (address == null ? null : (URL.parse(address)?.host ?? null))

export const workerTunnels = (connect: (signal: AbortSignal) => Promise<MessagePortMain>) => {
  const tunnels = new Map<string, Tunnel>()
  const byHost = new Map<string, Tunnel>()
  const drop = (tunnel: Tunnel) => {
    tunnel.controller.abort()
    tunnels.delete(tunnel.run)
    if (tunnel.host !== null) byHost.delete(tunnel.host)
  }
  return {
    /** Whether an address is a run on a worker's, as the runtime gives it, which a page reaches only through a tunnel. */
    is: (address: string) => workerPreviewTarget(address) !== null,
    /** The address a page loads for a run's: its tunnel's, made where there is none yet. Rejects where it can't be made. */
    reach: async (address: string): Promise<string> => {
      const target = workerPreviewTarget(address)
      if (target === null) throw new Error('That isn’t a run on a worker.')
      let tunnel = tunnels.get(target.id)
      if (tunnel === undefined) {
        const controller = new AbortController()
        const made = previewTunnel(connect, target, controller.signal)
        const kept: Tunnel = { run: target.id, made, controller, host: null, secret: null }
        tunnel = kept
        tunnels.set(target.id, kept)
        for (const old of [...tunnels.values()].slice(0, Math.max(0, tunnels.size - KEPT))) drop(old)
        void made.then(
          (local) => {
            if (controller.signal.aborted) return
            kept.host = local.host
            kept.secret = local.secret
            byHost.set(local.host, kept)
          },
          () => {
            if (tunnels.get(target.id) === kept) tunnels.delete(target.id)
          },
        )
      }
      const local = await tunnel.made
      return local.origin + target.path
    },
    /**
     * The secret a page's request carries, where it asks for a tunnel's origin and is the page's own going there or
     * something a document from that origin asks: a page elsewhere that asks it gets nothing added, and is refused.
     */
    secretFor: (request: PageRequest): string | null => {
      const host = hostOf(request.url)
      const tunnel = host === null ? undefined : byHost.get(host)
      if (tunnel === undefined || tunnel.secret === null) return null
      const from = request.resourceType === 'mainFrame' ? host : (hostOf(request.frameUrl) ?? hostOf(request.referrer))
      return from === host ? tunnel.secret : null
    },
    /** The run a page's address is of, by its launch's id, where the page is on a tunnel; null elsewhere. */
    runOf: (address: string): string | null => {
      const host = hostOf(address)
      return host === null ? null : (byHost.get(host)?.run ?? null)
    },
    /** Closes every tunnel, as Althar quits. */
    close: () => {
      for (const tunnel of tunnels.values()) drop(tunnel)
    },
  }
}

export type WorkerTunnels = ReturnType<typeof workerTunnels>
