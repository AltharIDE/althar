import { isAbsolute, sep } from 'node:path'

/**
 * A whole path as this system writes one, to compare with a folder's: Windows takes `/` for `\`, and the window names a
 * file with `/` there, as git does. Any other path is as it was given: elsewhere a name may hold a `\`.
 */
export const asHere = (path: string, own: string = sep, whole: (path: string) => boolean = isAbsolute): string =>
  own === '/' || !whole(path) ? path : path.replaceAll('/', own)
