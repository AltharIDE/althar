import { writeFile } from 'node:fs/promises'
import { join } from 'node:path'

import { type PictureType, pictureType } from '@althar/contracts'
import { app, BrowserWindow, dialog, type WebContents } from 'electron'

import { safeName } from '../canvases/downloadFiles'
import { answer } from '../ipc/ipc'
import { pictureAsked } from './pictureAddress'

/*
 * A picture in a thread saved on this computer (a screenshot the person sent,
 * one a lead showed): its full-size original, as the window draws it, by its
 * address (althar-picture://shot/<digest>). Main reads it through the
 * window's own session, so a window on another home has it as it draws it,
 * from what it fetched of that home's pictures. The save dialog opens in
 * Downloads, on the picture's own name with the extension its bytes say. The
 * window names no path, and nothing but a picture is written.
 */

/** How saving a picture went, as the window's thread says it (the kit's PictureSaved). */
export type PictureSaved = { readonly kind: 'saved' } | { readonly kind: 'cancelled' } | { readonly kind: 'failed'; readonly why: string }

const EXTENSIONS: Record<PictureType, string> = { 'image/png': 'png', 'image/jpeg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp' }

/** What a picture is saved as: its name without an extension of a picture's, made safe for any system's files, and the extension its bytes say. */
export const pictureFileName = (name: string, type: PictureType): string =>
  `${safeName(name.replace(/\.(?:png|jpe?g|gif|webp)$/i, '') || 'Picture')}.${EXTENSIONS[type]}`

const failed = (why: string): PictureSaved => ({ kind: 'failed', why })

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
  // Only the whole picture, by Althar's own address for it: never a smaller copy, nor anywhere else.
  const asked = typeof address === 'string' ? pictureAsked(address) : null
  if (typeof address !== 'string' || asked === null || asked.width !== null) return failed('This picture can’t be saved.')
  const bytes = await original(contents, address)
  const type = bytes === null ? null : pictureType(bytes)
  if (bytes === null || type === null) return failed('Couldn’t find this picture.')
  const window = BrowserWindow.fromWebContents(contents)
  const options = {
    defaultPath: join(app.getPath('downloads'), pictureFileName(typeof name === 'string' ? name.trim() : '', type)),
    filters: [{ name: `${EXTENSIONS[type].toUpperCase()} picture`, extensions: [EXTENSIONS[type]] }],
  }
  const chosen = window === null ? await dialog.showSaveDialog(options) : await dialog.showSaveDialog(window, options)
  if (chosen.canceled || chosen.filePath === undefined || chosen.filePath === '') return { kind: 'cancelled' }
  try {
    await writeFile(chosen.filePath, bytes)
    return { kind: 'saved' }
  } catch {
    return failed('Couldn’t save it there.')
  }
}

/** Answers the window's saves of its pictures. */
export const answerPictureSaves = () =>
  answer('althar:save-picture', (event, address: unknown, name: unknown) => savePicture(event.sender, address, name))
