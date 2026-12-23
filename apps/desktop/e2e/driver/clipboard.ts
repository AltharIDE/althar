import { readFileSync } from 'node:fs'

import type { App } from './app'
import { ELECTRON } from './electron'
import { NATIVE } from './native'

/** Puts the picture at `path`, a PNG, on the clipboard as a picture alone, as a screenshot's shortcut does: no file behind it. */
export const copyPicture = async (app: App, path: string): Promise<void> => {
  const electron = ELECTRON.get(app)
  if (electron !== undefined)
    return electron.electronApp.evaluate(
      async ({ clipboard, ClipboardItem }, bytes) =>
        clipboard.write([new ClipboardItem({ 'image/png': new Blob([Buffer.from(bytes, 'base64')], { type: 'image/png' }) })]),
      readFileSync(path, 'base64'),
    )
  const asks = NATIVE.get(app)
  if (asks === undefined) throw new Error('Not an app of the driver')
  await asks(`copy picture ${JSON.stringify(path)}`)
}
