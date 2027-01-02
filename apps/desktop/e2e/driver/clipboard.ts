import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'

import type { App } from './app'
import { ELECTRON } from './electron'
import { NATIVE } from './native'
import { onWayland } from './sway'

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

/** Reads a Mac's clipboard as another program does. */
const HTML_ON_MAC = "ObjC.import('AppKit'); ObjC.unwrap($.NSPasteboard.generalPasteboard.stringForType('public.html')) || ''"

/**
 * What another program finds on the clipboard as HTML, asked of the system: what a mail or a document would take of what was
 * copied. Empty where there is none. On Linux by `xclip`.
 */
export const htmlCopied = (): string => {
  const [program, ...given] =
    process.platform === 'darwin'
      ? ['osascript', '-l', 'JavaScript', '-e', HTML_ON_MAC]
      : process.platform === 'win32'
        ? [
            'powershell',
            '-NoProfile',
            '-Command',
            '[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Clipboard -Format Text -TextFormatType Html -Raw',
          ]
        : onWayland()
          ? ['wl-paste', '--no-newline', '--type', 'text/html']
          : ['xclip', '-o', '-selection', 'clipboard', '-t', 'text/html']
  const read = spawnSync(program!, given, { encoding: 'utf8' })
  if (read.error !== undefined) throw read.error
  // `xclip` fails where what is there isn't HTML.
  return read.status === 0 ? read.stdout : ''
}
