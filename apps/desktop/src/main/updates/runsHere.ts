import type { UpdateInfo } from 'electron-updater'

/*
 * Whether this computer can run a version the feed has. A version says what it needs beside what electron-updater reads itself
 * (`minimumSystemVersion`, a Mac's by its kernel): on Linux the C library, by its version (`minimumGlibc`). One that needs a
 * newer is as if there were none: put in place, it couldn't start, nor bring itself back.
 */

const parts = (version: string) => version.split('.').map(Number)

/** Whether `has` is `needs` or newer, part by part. A version that doesn't read as one is taken as new enough: nothing is held back on a guess. */
export const isAtLeast = (has: string, needs: string): boolean => {
  const [ours, theirs] = [parts(has), parts(needs)]
  if (ours.some(Number.isNaN) || theirs.some(Number.isNaN)) return true
  for (let at = 0; at < theirs.length; at++) {
    const by = (ours[at] ?? 0) - (theirs[at] ?? 0)
    if (by !== 0) return by > 0
  }
  return true
}

/** The C library this process runs on, where it is glibc. */
const glibc = (): string | undefined => {
  const report = process.report as (NodeJS.ProcessReport & { excludeNetwork?: boolean }) | undefined
  if (process.platform !== 'linux' || report === undefined) return undefined
  // Its addresses are looked up otherwise, which can take seconds.
  report.excludeNetwork = true
  const { header } = report.getReport() as { header?: { glibcVersionRuntime?: string } }
  return header?.glibcVersionRuntime
}

export const runsHere = (info: UpdateInfo, has: () => string | undefined = glibc): boolean => {
  const needs = (info as { minimumGlibc?: unknown }).minimumGlibc
  if (typeof needs !== 'string' && typeof needs !== 'number') return true
  const ours = has()
  return ours === undefined || isAtLeast(ours, String(needs))
}
