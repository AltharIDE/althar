import { lstatSync } from 'node:fs'

/**
 * Whether anything is at a path, a link whose end isn't there too. One that can't be looked at, as under a folder that
 * can't be read, is taken to be there, where `existsSync` says it isn't: nothing is forgotten, or marked gone, for it.
 */
export const there = (path: string): boolean => {
  try {
    lstatSync(path)
    return true
  } catch (failed) {
    const { code } = failed as NodeJS.ErrnoException
    return code !== 'ENOENT' && code !== 'ENOTDIR'
  }
}
