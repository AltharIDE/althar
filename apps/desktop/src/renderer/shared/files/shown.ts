import { type CanvasVersionFacts, isFileEntry } from '@althar/contracts'
import { type FileFormat, formatOf, nameOf, type ViewedFile } from '@althar/ui/files'
import type { CanvasKind } from '@althar/ui/thread'

import { canvasFileUrl, type FileAsked, fileUrl } from '../../../main/files/fileAddress'
import { platform } from '../words/device'

/*
 * Which files the window shows as what they are, and where its viewer reads
 * one from (`@althar/ui/files`): wherever one opens, in a thread, beside its
 * code, in the Changes view or as an artifact, it is asked here.
 */

/** What a file shows as in this window, or null where it doesn't: a phone's photo shows where the system can make a JPEG of it. */
export const shownAs = (path: string): FileFormat | null => {
  const format = formatOf(path)
  return format === 'photo' && platform !== 'darwin' ? null : format
}

/** Whether the window shows a file as what it is. */
export const showsFile = (path: string) => shownAs(path) !== null

/** Whether a file is handed on to the app its kind has: never a drawing, whose app is a browser, which runs the scripts in one. */
export const hasOwnApp = (path: string) => formatOf(path) !== null && !/\.svg$/i.test(path)

const isPhoto = (path: string) => formatOf(path) === 'photo'

/** A thread's file for the viewer: `name` where its path doesn't say it, as one sent with a message. */
export const viewedFile = ({ name, ...asked }: Omit<FileAsked, 'jpeg'> & { readonly name?: string }): ViewedFile => {
  const called = name ?? nameOf(asked.path)
  return {
    name: called,
    url: fileUrl({
      ...asked,
      ...(isPhoto(called) ? { jpeg: true } : {}),
      // A path that is an id says nothing of what the file is: its name does.
      ...(nameOf(asked.path) === called ? {} : { name: called }),
    }),
  }
}

/** An artifact's kind as the window draws it: a file its viewer shows apart from a picture, which the contract calls both. */
export const artifactKind = (version: { readonly kind: CanvasVersionFacts['kind']; readonly entry?: string }): CanvasKind =>
  version.kind === 'picture' && version.entry !== undefined && isFileEntry(version.entry) ? 'file' : version.kind

/** An artifact's version for the viewer. */
export const viewedCanvas = (canvasId: string, version: Pick<CanvasVersionFacts, 'number' | 'entry'>): ViewedFile => ({
  name: nameOf(version.entry),
  url: canvasFileUrl(canvasId, version.number, version.entry, isPhoto(version.entry)),
})
