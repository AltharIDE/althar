import type { MessagePortMain } from 'electron'
import { workerPreviewTarget } from '@althar/contracts'

import type { PageRun } from './page'
import { previewTunnel } from './workerPreview'

/*
 * The tunnels the pages beside the conversations reach runs on workers
 * through (ADR-100): one for each run, a loopback origin of its own on this
 * computer that answers only a request carrying its secret, made the first
 * time a page opens the run. The page loads the tunnel's own address, so it
 * goes back, forward and reloads as on any page.
 *
 * A tunnel belongs to the pages that opened it, by their owners, and lasts
 * as long as one of them may come back to it, asleep or awake: it closes
 * once every one of them has closed for good. Its secret goes only with what
 * one of those pages asks of it, and, for the page going there, only where
 * Althar sent it there (opened, typed, a move of its bar's) or where the
 * tunnel's own document sent it on: a site elsewhere that sends the page
 * there gets nothing added, and is refused.
 */

/** The longest a page Althar sent to a tunnel may take going there, redirects within it included: it ends as the navigation does, sooner. */
const SENT_FOR = 30_000

interface Tunnel {
  readonly run: PageRun
  readonly made: Promise<{ readonly origin: string; readonly host: string; readonly secret: string }>
  readonly controller: AbortController
  /** The owners whose pages opened it. */
  readonly owners: Set<string>
  /** Once made: the origin's host and the secret it asks for. */
  host: string | null
  secret: string | null
}

/** What a request from a page carries, as its session hears it, with the owner of the page that asks. */
export interface PageRequest {
  readonly url: string
  readonly owner: string | null
  readonly resourceType?: string
  /** The address of the frame that asks, where Electron knows it. */
  readonly frameUrl?: string | null
  readonly referrer?: string
}

/** What the window knows of a run as it opens it: where it answers there, and where it runs again. */
export type RunKnown = Omit<PageRun, 'projectId'>

const hostOf = (address: string | undefined | null) => (address == null ? null : (URL.parse(address)?.host ?? null))

export const workerTunnels = (connect: (signal: AbortSignal) => Promise<MessagePortMain>, now: () => number = Date.now) => {
  const tunnels = new Map<string, Tunnel>()
  const byHost = new Map<string, Tunnel>()
  /** Pages Althar sent to a tunnel, by owner: its host, and until when. */
  const sent = new Map<string, { readonly host: string; readonly until: number }>()
  const drop = (tunnel: Tunnel) => {
    tunnel.controller.abort()
    tunnels.delete(tunnel.run.id)
    if (tunnel.host !== null) byHost.delete(tunnel.host)
  }
  return {
    /** Whether an address is a run on a worker's, as the runtime gives it, which a page reaches only through a tunnel. */
    is: (address: string) => workerPreviewTarget(address) !== null,
    /**
     * The address an owner's page loads for a run's: its tunnel's, made where there is none yet, and the page sent
     * there. What the window knows of the run is kept with it. Rejects where it can't be made.
     */
    reach: async (owner: string, address: string, known?: RunKnown): Promise<string> => {
      const target = workerPreviewTarget(address)
      if (target === null) throw new Error('That isn’t a run on a worker.')
      let tunnel = tunnels.get(target.id)
      if (tunnel === undefined) {
        const controller = new AbortController()
        const made = previewTunnel(connect, target, controller.signal)
        const run: PageRun = {
          id: target.id,
          projectId: target.projectId,
          shown: known?.id === target.id ? known.shown : null,
          taskId: known?.id === target.id ? known.taskId : null,
          runnableId: known?.id === target.id ? known.runnableId : null,
        }
        const kept: Tunnel = { run, made, controller, owners: new Set(), host: null, secret: null }
        tunnel = kept
        tunnels.set(target.id, kept)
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
      tunnel.owners.add(owner)
      const local = await tunnel.made
      sent.set(owner, { host: local.host, until: now() + SENT_FOR })
      return local.origin + target.path
    },
    /** An owner's page sent to an address by Althar itself (typed, a move of its bar's): one on a tunnel it opened goes there. */
    heading: (owner: string, address: string | null) => {
      const host = hostOf(address)
      const tunnel = host === null ? undefined : byHost.get(host)
      if (host !== null && tunnel?.owners.has(owner) === true) sent.set(owner, { host, until: now() + SENT_FOR })
    },
    /**
     * Where Althar sent an owner's page has ended: the navigation committed or failed, or a document in the page started
     * one of its own, which never goes as Althar's.
     */
    settled: (owner: string) => void sent.delete(owner),
    /** The secret a page's request carries: see above for which. */
    secretFor: (request: PageRequest): string | null => {
      const host = hostOf(request.url)
      const tunnel = host === null ? undefined : byHost.get(host)
      if (tunnel === undefined || tunnel.secret === null || request.owner === null || !tunnel.owners.has(request.owner)) return null
      const from = hostOf(request.frameUrl) ?? hostOf(request.referrer)
      if (from === host) return tunnel.secret
      if (request.resourceType !== 'mainFrame') return null
      const going = sent.get(request.owner)
      return going !== undefined && going.host === host && going.until >= now() ? tunnel.secret : null
    },
    /** The run a page's address is of, where the page is on a tunnel; null elsewhere. */
    runOf: (address: string): PageRun | null => {
      const host = hostOf(address)
      return host === null ? null : (byHost.get(host)?.run ?? null)
    },
    /** An owner's page closed for good: the tunnels no other page opened close with it. */
    release: (owner: string) => {
      sent.delete(owner)
      for (const tunnel of tunnels.values()) {
        tunnel.owners.delete(owner)
        if (tunnel.owners.size === 0) drop(tunnel)
      }
    },
    /** Closes every tunnel, as Althar quits. */
    close: () => {
      for (const tunnel of tunnels.values()) drop(tunnel)
      sent.clear()
    },
  }
}

export type WorkerTunnels = ReturnType<typeof workerTunnels>
