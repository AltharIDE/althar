import type { FileSide } from '@althar/contracts'

import type { FileNamed } from '../workspaces/pictures'

/*
 * How the window's viewer asks for a file a thread shows: at an address of
 * Althar's own that the main process answers from the window's workspace, a piece
 * at a time (serveFile.ts). It names the thread and the path as the window
 * knows them, or a canvas's version; the workspace says whether there is such a
 * file. Pure, so the window and the main process share it.
 */

/** The scheme the window's viewer reads files by: `althar-file://thread/<threadId>/<path>`. */
export const FILE_SCHEME = 'althar-file'

/** The scheme the viewer's own code is read by, where it runs apart from the window: `althar-viewer://app/<file>`. */
export const VIEWER_SCHEME = 'althar-viewer'

export interface FileAsked {
  readonly threadId: string
  /** Its whole path, or as FindCode and the task's changes name it; a sent file's, its copy's id. */
  readonly path: string
  /** As it was before the task changed it, or one sent with a message; without it, as it is now. */
  readonly side?: FileSide
  /** What it was last changed by: a new one is a new address, so it is read again. */
  readonly version?: string
  /** As a JPEG, for a photo only the system can read. */
  readonly jpeg?: boolean
  /** What it is called, where its path doesn't say: a sent file's, which is what says what it is. */
  readonly name?: string
}

const query = (more: Readonly<Record<string, string | undefined>>) => {
  const said = Object.entries(more).flatMap(([key, value]) =>
    value === undefined || value === '' ? [] : [`${key}=${encodeURIComponent(value)}`],
  )
  return said.length === 0 ? '' : `?${said.join('&')}`
}

/** A file's address, for the window's viewer. */
export const fileUrl = ({ threadId, path, side, version, jpeg, name }: FileAsked): string =>
  `${FILE_SCHEME}://thread/${threadId}/${encodeURIComponent(path)}${query({ side, v: version, as: jpeg === true ? 'jpeg' : undefined, name })}`

/** A canvas version's entry's address, where a viewer draws it. */
export const canvasFileUrl = (canvasId: string, number: number, entry: string, jpeg = false): string =>
  `${FILE_SCHEME}://canvas/${canvasId}/${number}/${encodeURIComponent(entry)}${query({ as: jpeg ? 'jpeg' : undefined })}`

/** Where the window's bundle has a file of the viewer's code, as its build addresses it, for a worker to load it from. */
export const viewerCodeUrl = (url: string): string => `${VIEWER_SCHEME}://app/${url.slice(url.lastIndexOf('/assets/') + '/assets/'.length)}`

/** What an address asks for, by the name that says what it is, and whether as a JPEG, for a photo only the system can read; null for anything else. */
export const fileAsked = (url: string): { readonly file: FileNamed; readonly name: string; readonly jpeg: boolean } | null => {
  let parsed: URL
  let parts: ReadonlyArray<string>
  try {
    parsed = new URL(url)
    parts = parsed.pathname.slice(1).split('/').map(decodeURIComponent)
  } catch {
    return null
  }
  if (parsed.protocol !== `${FILE_SCHEME}:`) return null
  const jpeg = parsed.searchParams.get('as') === 'jpeg'
  const [id = '', ...rest] = parts
  if (!/^[a-z]+_[0-9a-f]{32}$/.test(id)) return null
  if (parsed.host === 'canvas') {
    const [number = '', path = ''] = rest
    return rest.length === 2 && /^[1-9]\d{0,8}$/.test(number) && path !== ''
      ? { file: { kind: 'canvas', canvasId: id, number: Number(number), path }, name: path, jpeg }
      : null
  }
  const [path = ''] = rest
  if (parsed.host !== 'thread' || rest.length !== 1 || path === '') return null
  const side = parsed.searchParams.get('side')
  if (side !== null && side !== 'before' && side !== 'sent') return null
  return { file: { kind: 'thread', threadId: id, path, side }, name: parsed.searchParams.get('name') ?? path, jpeg }
}
