import { copyFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

import { CHANNEL } from '../src/main/updates/channel.ts'

/*
 * An Electron release's feeds by both their names: `latest*.yml`, as electron-builder names them and 0.12 and older read them, and
 * `althar*.yml`, as every later app does (src/main/updates/channel.ts).
 *
 *   node scripts/feeds.ts <folder>   # the release's files, together
 */

/** The systems' feeds, as electron-builder names them. */
export const FEEDS = ['latest-mac.yml', 'latest.yml', 'latest-linux.yml'] as const

/** One of electron-builder's feeds by the name Althar reads it by. */
export const ourName = (feed: string): string => feed.replace(/^latest(?=[-.])/, CHANNEL)

export const nameBoth = (folder: string): void => {
  const missing = FEEDS.filter((name) => !readdirSync(folder).includes(name))
  if (missing.length > 0) throw new Error(`${folder} is missing ${missing.join(', ')}.`)
  for (const name of FEEDS) copyFileSync(join(folder, name), join(folder, ourName(name)))
}

if (import.meta.main) {
  const [folder] = process.argv.slice(2)
  if (folder === undefined) throw new Error('Say the folder that holds the release’s files.')
  nameBoth(folder)
}
