import type { App } from './app'
import { appKind } from './driver'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

/** The zooms a person reaches by the View menu's Zoom in and Zoom out, which are Chromium's steps. */
const STEPS = [0.5, 2 / 3, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3] as const
export type ZoomStep = (typeof STEPS)[number]

/** Zooms Althar to `to`, whatever it is at, as the View menu's items do, and waits for the window to be drawn so. */
export const zoomTo = async (app: App, to: ZoomStep) => {
  if (appKind() === 'electron') {
    const { electronApp, page } = ELECTRON.get(app)!
    const window = await electronApp.browserWindow(page)
    await window.evaluate((one, to) => one.webContents.setZoomFactor(to), to)
  } else {
    const ask = NATIVE.get(app)!
    await ask('zoom reset')
    const by = STEPS.indexOf(to) - STEPS.indexOf(1)
    for (let step = 0; step < Math.abs(by); step++) await ask(by > 0 ? 'zoom in' : 'zoom out')
  }
  await app.window.still()
}
