import { randomUUID } from 'node:crypto'
import { rename, rm, writeFile } from 'node:fs/promises'
import { basename, dirname, join } from 'node:path'

import { type PictureType, pictureType } from '@althar/contracts'
import { words } from '@althar/words'
import { app, BrowserWindow, dialog, type WebContents } from 'electron'

import { safeName } from '../canvases/downloadFiles'
import { answer } from '../ipc/ipc'
import { pictureAsked } from './pictureAddress'

/*
 * A picture in a thread saved on this computer (a screenshot the person sent,
 * one a lead showed): its full-size original, as the window draws it, by its
 * address (althar-picture://shot/<digest>). Main reads it through the
 * window's own session, so a window on another workspace has it as it draws it,
 * from what it fetched of that workspace's pictures. A picture the window holds
 * itself, with nothing kept behind it (the latest frame of a task's use of
 * this computer), comes as its own bytes, a `data:image/…;base64` address,
 * and is saved as it is. The save dialog opens in
 * Downloads, on the picture's own name with the extension its bytes say. The
 * window names no path, and nothing but a picture is written.
 */

/** How saving a picture went, as the window's thread says it (the kit's PictureSaved). */
export type PictureSaved = { readonly kind: 'saved' } | { readonly kind: 'cancelled' } | { readonly kind: 'failed'; readonly why: string }

const EXTENSIONS: Record<PictureType, string> = { 'image/png': 'png', 'image/jpeg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp' }

/** What a picture is saved as: its name without an extension of a picture's, made safe for any system's files, and the extension its bytes say. */
export const pictureFileName = (name: string, type: PictureType): string =>
  `${safeName(name.replace(/\.(?:png|jpe?g|gif|webp)$/i, '') || words.main.app.savePicture.name)}.${EXTENSIONS[type]}`

const failed = (why: string): PictureSaved => ({ kind: 'failed', why })

/** The most a picture the window sends as its own bytes may be: far past any screen's frame. */
const LARGEST = 64 * 1024 * 1024

/** A picture's own bytes, as the window holds them: base64 in a data address of a picture's type. */
const DATA = /^data:image\/(?:png|jpeg|gif|webp);base64,([A-Za-z0-9+/]*={0,2})$/

/** Where the original is: by Althar's address, read through the window's session, or given in the address itself; null for anything else. */
const sourceOf = (address: unknown): { readonly fetch: string } | { readonly bytes: Uint8Array } | null => {
  if (typeof address !== 'string') return null
  const asked = pictureAsked(address)
  // Only the whole picture: never a smaller copy.
  if (asked !== null) return asked.width === null ? { fetch: address } : null
  if (address.length > (LARGEST / 3) * 4 + 64) return null
  const data = DATA.exec(address)?.[1]
  return data === undefined ? null : { bytes: new Uint8Array(Buffer.from(data, 'base64')) }
}

/** The original's bytes, through the session the window draws it in; null where it can't be had. */
const original = async (contents: WebContents, address: string): Promise<Uint8Array | null> => {
  try {
    const answered = await contents.session.fetch(address)
    return answered.ok ? new Uint8Array(await answered.arrayBuffer()) : null
  } catch {
    return null
  }
}

export const savePicture = async (contents: WebContents, address: unknown, name: unknown): Promise<PictureSaved> => {
  // The whole picture, by Althar's own address for it or as its own bytes: never a smaller copy, nor anywhere else.
  const source = sourceOf(address)
  if (source === null) return failed(words.main.app.savePicture.cannot)
  const bytes = 'bytes' in source ? source.bytes : await original(contents, source.fetch)
  const type = bytes === null ? null : pictureType(bytes)
  if (bytes === null || type === null) return failed(words.main.app.savePicture.notFound)
  const window = BrowserWindow.fromWebContents(contents)
  const options = {
    defaultPath: join(app.getPath('downloads'), pictureFileName(typeof name === 'string' ? name.trim() : '', type)),
    filters: [{ name: words.main.app.savePicture.kind(EXTENSIONS[type].toUpperCase()), extensions: [EXTENSIONS[type]] }],
  }
  const chosen = window === null ? await dialog.showSaveDialog(options) : await dialog.showSaveDialog(window, options)
  if (chosen.canceled || chosen.filePath === undefined || chosen.filePath === '') return { kind: 'cancelled' }
  // Written aside in the same folder, then moved into place whole: the name chosen never holds half a picture, to the
  // person's file manager or anything watching it, and a failed write leaves a picture already there as it was.
  const aside = join(dirname(chosen.filePath), `.${basename(chosen.filePath)}.${randomUUID()}`)
  try {
    await writeFile(aside, bytes)
    await rename(aside, chosen.filePath)
    return { kind: 'saved' }
  } catch {
    return failed(words.main.app.savePicture.failed)
  } finally {
    await rm(aside, { force: true }).catch(() => undefined)
  }
}

/** Answers the window's saves of its pictures. */
export const answerPictureSaves = () =>
  answer('althar:save-picture', (event, address: unknown, name: unknown) => savePicture(event.sender, address, name))
