import { globSync, readFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { join } from 'node:path'

import { type Browser, chromium, type Locator } from '@playwright/test'

import type { App, Loc } from './app'
import { appKind, expect, launch } from './driver'
import { locatorOf } from './electron'

/*
 * What a file open in the window's viewer shows. Both apps draw it with the desktop's own viewer: Electron's in the window's
 * page, the native app's in a page of its web helper's, painted into the window. A spec reads either with Playwright's locators.
 */

export interface Files {
  /** What the viewer in `panel` draws, of the file `panel` is named by, or of `name`. */
  shownIn(panel: Loc, name?: string): Promise<Locator>
  close(): Promise<void>
}

const freePort = () =>
  new Promise<number>((done, fail) => {
    const server = createServer()
    server.once('error', fail)
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      server.close(() => (typeof address === 'object' && address !== null ? done(address.port) : fail(new Error('No port'))))
    })
  })

/** The end of what the app and Chromium wrote down, which says why the helper isn't there. */
const written = (home: string) =>
  ['native.log', join('profile', 'web', 'cache', '**', 'cef.log')]
    .flatMap((name) => globSync(name, { cwd: home }))
    .map((name) => `${name}:\n${readFileSync(join(home, name), 'utf8').slice(-2_000)}`)
    .join('\n')

/** Launches the app on `home` as every spec does, with a way into what its viewer draws. */
export const launchWithFiles = async (home: string, env: Record<string, string> = {}): Promise<{ app: App; files: Files }> => {
  if (appKind() === 'electron') {
    const app = await launch(home, env)
    return { app, files: { shownIn: (panel) => Promise.resolve(locatorOf(panel)), close: async () => {} } }
  }
  // Chromium's own debugging, which the helper has only where it is built with its test hooks.
  const port = await freePort()
  const app = await launch(home, { ...env, ALTHAR_WEB_DEVTOOLS_PORT: String(port) })
  let browser: Browser | undefined
  const files: Files = {
    shownIn: async (panel, file) => {
      await panel.waitFor()
      // What stood in the way, for a failure to say: the helper didn't answer, or has other pages.
      let saw = 'nothing yet'
      const pages = async () => {
        browser ??= await chromium.connectOverCDP(`http://127.0.0.1:${port}`).catch((error: unknown) => {
          saw = `no helper on its port: ${String(error)}\n${written(home)}`
          return undefined
        })
        const all = browser?.contexts().flatMap((context) => context.pages()) ?? []
        if (browser !== undefined) saw = `the pages ${all.map((page) => page.url()).join(', ') || '(none)'}`
        return all.filter((page) => page.url().startsWith('althar-canvas://viewer/'))
      }
      // The panel's name is its file's, which its page's address says too.
      const name = file ?? (await panel.getAttribute('aria-label'))
      const named = async () => (await pages()).findLast((page) => new URL(page.url()).searchParams.get('name') === name)
      await expect
        .poll(async () => ((await named()) === undefined ? saw : 'its page'), { message: `The viewer shows ${name}` })
        .toBe('its page')
      return (await named())!.locator('body')
    },
    close: async () => await browser?.close(),
  }
  return { app, files }
}
