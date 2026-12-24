/*
 * Which of a release's feeds the updater reads (ADR-024). A release carries two for each system. `althar*.yml` names the newest
 * version there is, and every app that has this file reads it. `latest*.yml` is what electron-updater reads unless told otherwise, so
 * all that 0.12 and older can: once Althar is the native app, it names the last Electron version for good
 * (apps/native/scripts/package/olderFeeds.ts), so whoever is on an older one goes to that version first, which can tell whether
 * the native app opens here (runsHere.ts, trial.ts), and knows its store. Until then the two are the same (scripts/feeds.ts).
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
