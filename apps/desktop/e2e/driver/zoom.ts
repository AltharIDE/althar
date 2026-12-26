import type { App } from './app'
import { appKind } from './driver'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

/** A zoom the View menu's Zoom in and Zoom out reach, from 100% at 0: each press is half a level, a level a fifth bigger. */
export const zoomOf = (level: number) => 1.2 ** level

/** Zooms Althar to `level`, whatever it is at, as the View menu's items do, and waits for the window to be drawn so. */
export const zoomTo = async (app: App, level: number) => {
  if (appKind() === 'electron') {
    const { electronApp, page } = ELECTRON.get(app)!
    const window = await electronApp.browserWindow(page)
    await window.evaluate((one, level) => one.webContents.setZoomLevel(level), level)
  } else {
    const ask = NATIVE.get(app)!
    await ask('zoom reset')
    for (let step = 0; step < Math.abs(level) * 2; step++) await ask(level > 0 ? 'zoom in' : 'zoom out')
  }
  await app.window.still()
}
