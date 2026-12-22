import type { App } from './app'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

const electronWindow = (app: App) => {
  const electron = ELECTRON.get(app)
  if (electron === undefined) throw new Error('Not an app of the driver')
  return electron.electronApp.browserWindow(electron.page)
}

/**
 * Tells the app's window it went into full screen, or came out, as the system tells it: a spec's window is kept clear of
 * the person's screen, so it never fills it. Electron's by the window's own events, the native app's by its hook.
 */
export const tellFullScreen = async (app: App, on: boolean): Promise<void> => {
  const asks = NATIVE.get(app)
  if (asks !== undefined) return void (await asks(`full screen ${on ? 'in' : 'out'}`))
  await (await electronWindow(app)).evaluate((one, event) => one.emit(event), on ? 'enter-full-screen' : 'leave-full-screen')
}

/** Fills the screen with the app's window, or takes it back out, by the system itself, as the menu's Full Screen does. */
export const fillScreen = async (app: App, on: boolean): Promise<void> => {
  if ((await fillsScreen(app)) === on) return
  const asks = NATIVE.get(app)
  if (asks !== undefined) return void (await asks('menu fill'))
  await (await electronWindow(app)).evaluate((one, filled) => one.setFullScreen(filled), on)
}

/** Whether the system says the app's window fills the screen. */
export const fillsScreen = async (app: App): Promise<boolean> => {
  const asks = NATIVE.get(app)
  if (asks !== undefined) return (await asks('window')).fullScreen === true
  return (await electronWindow(app)).evaluate((one) => one.isFullScreen())
}
