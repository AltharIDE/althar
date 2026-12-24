import { aloudInNative, aloudInPage } from './aloud'
import type { App } from './app'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

/** What a screen reader reads of the app's window now, a line for each thing it stops at. */
export const readAloud = async (app: App) => {
  const ask = NATIVE.get(app)
  return ask === undefined ? aloudInPage(ELECTRON.get(app)!.page) : aloudInNative(ask)
}
