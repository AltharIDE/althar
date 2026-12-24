import { execFileSync } from 'node:child_process'

import type { Needs } from '../../../desktop/scripts/feed.ts'

/*
 * What the native app needs of a computer, which is more than Electron's did. Its feed says so, and an app that updates itself
 * leaves a version it couldn't open alone (apps/desktop/src/main/updates/runsHere.ts): put in place, that one could neither start
 * nor bring the old one back. So the packages are held to what is said here.
 */

/** Apple's oldest system Althar opens on, and its kernel, by which the updater compares: the Node it carries is built for no older. */
export const OLDEST_MAC = '13.5'
const OLDEST_MAC_KERNEL = '22.6.0'

/** The oldest C library on Linux: RHEL 9's, before Debian 12's and Ubuntu 22.04's. */
export const OLDEST_GLIBC = '2.34'

/** What the feed says of it, on a system, and that the app can be tried before it is put in place (crates/app/src/trial.rs). */
export const needsOn = (platform: string): Needs => ({
  ...(platform === 'darwin' ? { minimumSystemVersion: OLDEST_MAC_KERNEL } : platform === 'linux' ? { minimumGlibc: OLDEST_GLIBC } : {}),
  trial: '1',
})

/** What glibc names by what it does rather than by its version, and the version it came with. */
const NAMED: Readonly<Record<string, string>> = { ABI_DT_RELR: '2.36' }
/** Newer than any: a name this doesn't know is asked about, not passed over. */
const UNKNOWN = '99'

/** The newest glibc a program can't start without, from what `readelf -V` says of it: a version asked for weakly is done without. */
export const glibcIn = (said: string): string => {
  const asked = [...said.matchAll(/Name: GLIBC_(\w[\w.]*)\s+Flags: (\w+)/g)]
    .filter(([, , flags]) => flags !== 'WEAK')
    .map(([, version]) => (/^\d/.test(version!) ? version! : (NAMED[version!] ?? UNKNOWN)))
  return asked.toSorted((one, other) => one.localeCompare(other, 'en', { numeric: true })).at(-1) ?? '0'
}

/** Fails where a program needs a newer glibc than the feed says. */
export const assertGlibc = (program: string) => {
  const needs = glibcIn(execFileSync('readelf', ['-VW', program], { encoding: 'utf8', maxBuffer: 1 << 28 }))
  if (needs.localeCompare(OLDEST_GLIBC, 'en', { numeric: true }) > 0)
    throw new Error(`${program} needs glibc ${needs}, and Althar says it opens on ${OLDEST_GLIBC} (scripts/package/needs.ts).`)
}
