import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import type { Shot } from '@althar/runtime'
import { app, type BrowserWindow, shell, type UtilityProcess, type WebContents } from 'electron'

import { reachesAlthar } from '../canvases/views'
import type { HeldPreferences } from '../preferences/heldPreferences'
import { tell } from '../ipc/ipc'
import { type Heard, ownersIn, type RuntimeProcess } from '../runtimeProcess/runtimeProcess'
import { pageWindow } from './screenshotWindow'
import { takeScreenshot } from './screenshots'
import type { Windows } from '../windows/windows'
import { outsideOf } from './addresses'
import { type Bridge, bridgeOf } from './bridge'
import { browserAgent } from './devices'
import { handlePages } from './ipc'
import { ownersOnDisk, partitionsIn, type Pages, startPages } from './pages'
import { workerTunnels } from './workerTunnels'

/*
 * The pages beside the conversations, as main holds them (ADR-100), once the
 * app is ready: each in its owner's own session, what the window asks of
 * them (ipc.ts), and the runtime's tools reaching them through its own
 * process alone (bridge.ts). What a page kept goes as its task is settled,
 * and, once the runtime is ready, for tasks settled while Althar wasn't
 * running. And the screenshots an agent asks for, of a page offscreen
 * (screenshots.ts), which reach none of Althar's own ports.
 */

export interface BrowserOptions {
  /** The folder main runs from in the build, which the overlay's script is found from. */
  readonly here: string
  readonly runtime: Pick<RuntimeProcess, 'current' | 'hear' | 'listening' | 'settledAmong' | 'port'>
  readonly windows: Pick<Windows, 'all' | 'local' | 'mineLocal'>
  readonly preferences: Pick<HeldPreferences, 'read' | 'now'>
  readonly quitting: () => boolean
}

export const startBrowser = ({ here, runtime, windows, preferences, quitting }: BrowserOptions) => {
  /* The pages beside the conversations (pages.ts), once the app is ready. */
  let pages: Pages | undefined
  /* How the runtime's tools reach them (bridge.ts): the runtime's own process alone. */
  let bridge: Bridge | undefined
  /* The tunnels pages reach runs on workers through (workerTunnels.ts): pages are this computer's workspace's, so its runtime's. */
  const tunnels = workerTunnels(async () => runtime.port())

  /** Takes a screenshot an agent asked for, offscreen, and answers with it or why not (screenshots.ts). */
  const screenshot: Heard = (message, child) => {
    const { requestId, shot } = message
    if (requestId === undefined || shot === undefined) return
    void takeScreenshot(shot, pageWindow, undefined, (url) => reachesAlthar(url, runtime.listening)).then(
      (value) => child.postMessage({ type: 'screenshot-taken', requestId, value }),
      (error: unknown) =>
        child.postMessage({ type: 'screenshot-taken', requestId, error: error instanceof Error ? error.message : String(error) }),
    )
  }
  /** A call from a tool of the runtime's on the page beside a conversation, answered in words (bridge.ts). */
  const pageCall: Heard = (message, child) => {
    if (bridge?.handle(child, message) === true) return
    if (typeof message.requestId === 'string' && bridge === undefined && message.type === 'page')
      child.postMessage({ type: 'page-done', requestId: message.requestId, error: 'Althar’s pages aren’t ready yet.' })
  }
  runtime.hear('screenshot', screenshot)
  runtime.hear('page', pageCall)
  runtime.hear('page-cancel', pageCall)
  runtime.hear('settled', (message) => {
    void pages?.moment('settled', ownersIn(message.owners)).catch(() => undefined)
  })
  // What pages kept for tasks that were settled while Althar wasn't running goes now, where the person keeps it only that long.
  runtime.hear('runtime-ready', () => {
    void ownersOnDisk(partitionsIn(app.getPath('userData')))
      .then((owners) => runtime.settledAmong(owners.map((owner) => owner.id)))
      .then((settled) => pages?.moment('settled', settled))
      .catch(() => undefined)
  })
  /* The end-to-end tests drive a page as a tool of the runtime's does, through the same bridge. Packaged builds leave this out. */
  if (__ALTHAR_TEST_HOOKS__)
    (globalThis as unknown as { drivePage: (owner: string, call: unknown) => Promise<unknown> }).drivePage = (owner, call) =>
      bridge === undefined ? Promise.resolve({ error: 'Althar’s pages aren’t ready yet.' }) : bridge.request(owner, call)
  /* The end-to-end tests take one as an agent would, straight from the main process (e2e/screenshots.spec.ts). Packaged builds leave this out. */
  if (__ALTHAR_TEST_HOOKS__)
    Object.assign(globalThis, {
      takeScreenshot: (shot: Shot) => takeScreenshot(shot, pageWindow, undefined, (url) => reachesAlthar(url, runtime.listening)),
      // A port Althar's runtime listens on, as it says once ready, for a spec without the runtime (e2e/screenshots.spec.ts).
      listenAs: (port: number) => void runtime.listening.add(port),
    })

  /** Tells every window on this computer's workspace. */
  const tellLocal = (told: (contents: WebContents) => void) => {
    for (const window of windows.local()) if (!window.isDestroyed()) told(window.webContents)
  }

  return {
    /** Starts the pages, each in its own session (ADR-100), once the app is ready; what a quit cut short of clearing goes first. */
    start: () => {
      const overlay = readFileSync(join(here, '../overlay/overlay.js'), 'utf8')
      pages = startPages({
        overlay: () => overlay,
        keep: () => preferences.now().browserCookies,
        partitions: partitionsIn(app.getPath('userData')),
        // A page's own address goes out as it is, plain http: on another host too, where a link from the window's own page wouldn't.
        outside: (address) => {
          const out = outsideOf(address)
          if (out !== null) void shell.openExternal(out)
        },
        tell: (state) => tellLocal((contents) => tell(contents, 'althar:page', state)),
        pressed: (owner, key) => tellLocal((contents) => tell(contents, 'althar:page-key', owner, key)),
        closed: (owner) => tellLocal((contents) => tell(contents, 'althar:page-closed', owner)),
        chrome: process.versions.chrome,
        agent: browserAgent(app.userAgentFallback),
        // A page a lead opened, or woke, with no window showing it: the windows place it beside its conversation.
        opened: (owner) => tellLocal((contents) => tell(contents, 'althar:page-opened', owner)),
        windows: () => [...windows.all()].filter((window) => !window.isDestroyed()).length,
        quitting,
        tunnels,
      })
      handlePages(pages, windows.mineLocal)
      bridge = bridgeOf({
        pages,
        isRuntime: (from) => from !== undefined && from === runtime.current(),
        reply: (to, requestId, done) => {
          try {
            ;(to as UtilityProcess).postMessage({ type: 'page-done', requestId, ...done })
          } catch {
            // The runtime went with the question: nothing is left to hear the answer.
          }
        },
      })
      void preferences.read.then(() => pages?.moment('started')).catch(() => undefined)
    },
    /** Whether web contents are a page beside a conversation: the web's, not Althar's. */
    has: (contents: WebContents) => pages?.has(contents) === true,
    /** Hides the pages a window showed: they stay, for a window opened after to show again. */
    hideIn: (window: BrowserWindow) => pages?.hideIn(window),
    /** Clears the cookies of pages that keep them only until Althar quits, as it goes. */
    quit: () => {
      tunnels.close()
      return pages?.moment('quit')
    },
  }
}
