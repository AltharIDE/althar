/*
 * Which of a release's feeds the updater reads (ADR-024). A release carries two for each system. `althar*.yml` names the newest
 * version there is, and every app that has this file reads it. `latest*.yml` is what electron-updater reads unless told otherwise, so
 * all that 0.12 and older can: once Althar is the native app, it names the last Electron version for good
 * (apps/native/scripts/package/olderFeeds.ts), so whoever is on an older one goes to that version first, which can tell whether
 * the native app opens here (runsHere.ts, trial.ts), and knows its store. Until then the two are the same (scripts/feeds.ts).
 *
 * A computer the newest version can't open on stays on the Electron app, and hears of its patches by the other feed, as every
 * native release names the last Electron version there is (`orPatches`).
 */

export const CHANNEL = 'althar'

/** What of electron-updater this sets. */
interface Follows {
  channel: string | null
  allowDowngrade: boolean
}

/** Has the updater read our feed, and still take nothing older than this app. */
export const follow = (updater: Follows): void => {
  updater.channel = CHANNEL
  // Naming a channel lets electron-updater go down to one's older version.
  updater.allowDowngrade = false
}

/** The feed that names the last Electron version once Althar is the native app. */
const ELECTRONS = 'latest'

/** Whether an ask failed as the newest release has no feed by our name. */
const unnamed = (error: unknown): boolean =>
  typeof error === 'object' && error !== null && (error as { readonly code?: unknown }).code === 'ERR_UPDATER_CHANNEL_FILE_NOT_FOUND'

/**
 * Asks for the newest version, and where that can't be on this computer, for a patch of the Electron app's. A release with no feed
 * by our name, as one cut before the release names both, is read by the name every one has: else nobody on this app would hear
 * of it, nor of any after it.
 */
export const orPatches = async <T>(updater: Follows, ask: () => Promise<T>, cantBeHere: () => boolean): Promise<T> => {
  try {
    const newest = await ask()
    if (!cantBeHere()) return newest
  } catch (error) {
    if (!unnamed(error)) throw error
  }
  updater.channel = ELECTRONS
  updater.allowDowngrade = false
  try {
    return await ask()
  } finally {
    follow(updater)
  }
}
