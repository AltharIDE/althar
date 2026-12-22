import type { App } from './app'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

/**
 * Tells the app's window it went into full screen, or came out, as the system tells it: a spec's window is kept clear of
 * the person's screen, so it never fills it. Electron's by the window's own events, the native app's by its hook.
 */
export const tellFullScreen = async (app: App, on: boolean): Promise<void> => {
  const asks = NATIVE.get(app)
  if (asks !== undefined) return void (await asks(`full screen ${on ? 'in' : 'out'}`))
  const electron = ELECTRON.get(app)
  if (electron === undefined) throw new Error('Not an app of the driver')
  const window = await electron.electronApp.browserWindow(electron.page)
  await window.evaluate((one, event) => one.emit(event), on ? 'enter-full-screen' : 'leave-full-screen')
}
