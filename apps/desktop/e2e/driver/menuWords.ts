import type { App } from './app'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

/* The words of the app's menu, which language.spec.ts reads as the language changes. */

/** The labels of the app's menus and of each of their items, as the menu stands now. */
export const menuWords = async (app: App): Promise<ReadonlyArray<string>> => {
  const asks = NATIVE.get(app)
  if (asks !== undefined) return (await asks('menu')).items as ReadonlyArray<string>
  const electron = ELECTRON.get(app)
  if (electron === undefined) throw new Error('Not an app of the driver')
  return electron.electronApp.evaluate(({ Menu }) =>
    (Menu.getApplicationMenu()?.items ?? []).flatMap((item) => [item.label, ...(item.submenu?.items ?? []).map((one) => one.label)]),
  )
}
