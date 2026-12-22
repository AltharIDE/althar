import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { App, Loc } from './app'
import { expect } from './driver'
import { ELECTRON } from './electron'

/*
 * What a few specs read past what a person sees: Electron's through its main process and page, the native app's off the
 * pixels of a shot, where it has a counterpart at all.
 */

const electronOf = (app: App) => {
  const found = ELECTRON.get(app)
  if (found === undefined) throw new Error('Not an Electron app of the driver')
  return found
}

/** The colour of the native window's bottom left pixel, which is bare paper, as `#RRGGBB`. */
const nativePaper = async (app: App): Promise<string> => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-paper-'))
  const path = join(folder, 'shot.png')
  try {
    await app.window.screenshot({ path })
    const hex = execFileSync('convert', [path, '-gravity', 'SouthWest', '-crop', '1x1+2+2', '-format', '%[hex:p{0,0}]', 'info:'], {
      encoding: 'utf8',
    })
    return `#${hex.trim().slice(0, 6).toUpperCase()}`
  } finally {
    rmSync(folder, { recursive: true, force: true })
  }
}

/** The window's own paper, under what it draws: Electron's windows' background colours, the native window's pixel. */
export const paper = async (app: App): Promise<ReadonlyArray<string>> =>
  app.kind === 'native'
    ? [await nativePaper(app)]
    : electronOf(app).electronApp.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().map((one) => one.getBackgroundColor()))

/** The page's own background, as CSS says it; the native app has the one surface, so its pixel. */
export const pageColour = async (app: App): Promise<string> => {
  if (app.kind === 'electron') return electronOf(app).page.evaluate(() => getComputedStyle(document.body).backgroundColor)
  const hex = await nativePaper(app)
  return `rgb(${[1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16)).join(', ')})`
}

/** What the system's own chrome is told to be; the native app draws all of its own, so the theme it shows. */
export const chromeTheme = (app: App): Promise<string> =>
  app.kind === 'native' ? app.window.appearance() : electronOf(app).electronApp.evaluate(({ nativeTheme }) => nativeTheme.themeSource)

/**
 * Whether the system is dark, the app as the system is. The native app says nothing of it: a Mac's is asked of the
 * system, and elsewhere the specs' display has none to ask, which is light.
 */
export const systemDark = async (app: App): Promise<boolean> => {
  if (app.kind === 'electron') return electronOf(app).electronApp.evaluate(({ nativeTheme }) => nativeTheme.shouldUseDarkColors)
  if (process.platform !== 'darwin') return false
  try {
    return execFileSync('defaults', ['read', '-g', 'AppleInterfaceStyle'], { encoding: 'utf8' }).trim() === 'Dark'
  } catch {
    // Unset where the system is light.
    return false
  }
}

/** The settings row lit for having been sent to it. The native window draws no such glow, so it finds none. */
export const litRow = (app: App): Loc => {
  if (app.kind === 'native') return app.window.getByRole('listitem', { name: 'lit' })
  const { page, locate } = electronOf(app)
  return locate(page.locator('[class*="glow"]'))
}

/**
 * Watches the window's calls of `tag`, from before they are made; what it returns waits until `count` of them were
 * answered well. The native app's calls aren't seen from outside it: what a spec reads after its reload, which starts
 * the app again, is what shows there that they were kept.
 */
export const answered = async (app: App, tag: string, count: number): Promise<() => Promise<void>> => {
  if (app.kind === 'native') return async () => {}
  const { page } = electronOf(app)
  // Observe completion without reading the profile database, which the runtime holds exclusively.
  await page.evaluate(
    ([tag, count]) => {
      const state = window as unknown as { kept: number }
      state.kept = 0
      const pending = new Set<string>()
      const watched = new WeakSet<MessagePort>()
      const packets = (value: unknown): Record<string, unknown>[] =>
        Array.isArray(value)
          ? value.flatMap(packets)
          : typeof value === 'object' && value !== null
            ? [value as Record<string, unknown>]
            : []
      // oxlint-disable-next-line typescript/unbound-method -- applied to the port it was called on
      const post = MessagePort.prototype.postMessage
      MessagePort.prototype.postMessage = function (this: MessagePort, ...args: Parameters<MessagePort['postMessage']>) {
        for (const packet of packets(args[0])) {
          if (packet._tag !== 'Request' || packet.tag !== tag) continue
          pending.add(String(packet.id))
          if (watched.has(this)) continue
          watched.add(this)
          const heard = (event: MessageEvent<unknown>) => {
            for (const reply of packets(event.data)) {
              if (reply._tag !== 'Exit' || !pending.delete(String(reply.requestId))) continue
              if ((reply.exit as { _tag?: string } | undefined)?._tag === 'Success') state.kept += 1
              if (state.kept === count) {
                MessagePort.prototype.postMessage = post
                this.removeEventListener('message', heard)
              }
            }
          }
          this.addEventListener('message', heard)
        }
        post.apply(this, args)
      } as MessagePort['postMessage']
    },
    [tag, count] as const,
  )
  return () => expect.poll(() => page.evaluate(() => (window as unknown as { kept: number }).kept)).toBe(count)
}
