import { existsSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

/*
 * Althar opened again while it quits. The one quitting holds the profile until its runtime has stopped, seconds where agents
 * work, and is handed the second launch as ever, with no window left to bring forward: nothing opened. So it says in the
 * window's folder that it quits, and a launch that finds the profile held and that said waits for it to go, then opens in
 * its place, on the link it was given. So does an update's own launch of the new version.
 */

const saidIn = (folder: string) => join(folder, 'quitting')
/** How often it looks. */
const EVERY = 100

/** Says that this Althar quits, to a launch from now on. One it can't be said to is handed over as ever. */
export const quits = (folder: string): void => {
  try {
    writeFileSync(saidIn(folder), '')
  } catch {
    // A full disk, say.
  }
}

/* The launch has no window yet, and nobody to answer. */
const rest = (ms: number) => void Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms)

/**
 * Whether this launch holds the profile: at once, or `after` the Althar quitting let it go, `within` ms at most, by when that
 * one has ended itself. Else it is another's, which was handed this one's arguments.
 */
export const holdsProfile = (lock: () => boolean, folder: string, within: number, wait = rest): 'at once' | 'after' | false => {
  let waited = 0
  while (!lock()) {
    if (waited >= within || !existsSync(saidIn(folder))) return false
    wait(EVERY)
    waited += EVERY
  }
  // Said by one that has gone, crashed or not.
  rmSync(saidIn(folder), { force: true })
  return waited === 0 ? 'at once' : 'after'
}
