import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

/*
 * Which version of Althar last opened a profile's store, kept beside it: a
 * version too old for the store reads it here, to say which one to install.
 * The store can't be asked, as an older one doesn't open it.
 */

const fileIn = (profile: string) => join(profile, 'opened-by.json')
/** Also so that what a file says goes no further than an address of a release. */
const VERSION = /^\d+\.\d+\.\d+(-[\w.]+)?$/

/** The version that opened it last; null where none said, as none before 0.14.0 did. */
export const lastOpenedBy = (profile: string): string | null => {
  try {
    const kept: unknown = JSON.parse(readFileSync(fileIn(profile), 'utf8'))
    const version = typeof kept === 'object' && kept !== null ? (kept as Record<string, unknown>).version : undefined
    return typeof version === 'string' && VERSION.test(version) ? version : null
  } catch {
    return null
  }
}

/** Kept as the store has opened. A build with no version of its own (0.0.0) says nothing. */
export const openedBy = (profile: string, version: string) => {
  if (version === '0.0.0' || lastOpenedBy(profile) === version) return
  writeFileSync(fileIn(profile), `${JSON.stringify({ version })}\n`)
}
