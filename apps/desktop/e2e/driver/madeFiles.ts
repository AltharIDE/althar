import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { App, Loc } from './app'
import { expect } from './driver'
import { ELECTRON } from './electron'

/** A file as a message is given one. */
export interface MadeFile {
  readonly name: string
  readonly type: string
  readonly bytes: Buffer
}

/**
 * Drops files on a field with nothing on disk behind any but the pictures, which the window reads itself. Electron's page
 * makes them all; the native app is only ever given paths, so there each that isn't a picture is gone from the disk by the
 * time it is let go.
 */
export const dropMade = async (app: App, field: Loc, files: ReadonlyArray<MadeFile>): Promise<void> => {
  const over = app.window.getByText('Drop to add to your message')
  if (app.kind === 'native') {
    const folder = mkdtempSync(join(tmpdir(), 'althar-made-'))
    for (const file of files) writeFileSync(join(folder, file.name), file.bytes)
    const letGo = await field.dragFiles(files.map((file) => join(folder, file.name)))
    await expect(over).toBeVisible()
    for (const file of files) if (!file.type.startsWith('image/')) rmSync(join(folder, file.name))
    await letGo()
    return expect(over).toHaveCount(0)
  }
  const electron = ELECTRON.get(app)
  if (electron === undefined) throw new Error('Not an app of the driver')
  const { page } = electron
  await field.focus()
  const target = page.locator(':focus')
  const dataTransfer = await page.evaluateHandle(
    (given) => {
      const transfer = new DataTransfer()
      for (const file of given)
        transfer.items.add(new File([Uint8Array.from(atob(file.base64), (char) => char.charCodeAt(0))], file.name, { type: file.type }))
      return transfer
    },
    files.map((file) => ({ name: file.name, type: file.type, base64: file.bytes.toString('base64') })),
  )
  await target.dispatchEvent('dragenter', { dataTransfer })
  await expect(over).toBeVisible()
  await target.dispatchEvent('drop', { dataTransfer })
  await expect(over).toHaveCount(0)
}
