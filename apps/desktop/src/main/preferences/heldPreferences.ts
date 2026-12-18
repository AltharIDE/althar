import { type AppPreferences, DEFAULT_PREFERENCES, doNotTrack, isPreferenceKey, OWN_CONTROL, type PreferenceKey } from './appPreferences'
import { claimOnce } from './claimOnce'
import { crashConsent } from './crashConsent'
import { answer } from '../ipc/ipc'
import { readAppPreferences, writeAppPreference } from './preferences'

/*
 * The app's own preferences (appPreferences.ts) as this launch holds them:
 * where each starts until the profile's desktop.json is read, then as kept
 * there. The window reads them and changes one through here; a change waits
 * for that read, so the read can't undo it, is kept, and is then acted on at
 * once. Usage data and crash reports each pause as soon as their switch is
 * changed, before the change is kept, and go on only as the kept one says
 * (crashConsent.ts).
 */

export interface PreferencesOptions {
  readonly profile: () => string
  /** Acts on them as they were kept, once they are read. */
  readonly read: (kept: AppPreferences) => void
  /** Acts on a change the window made to one, once it is kept. */
  readonly changed: (key: PreferenceKey, now: AppPreferences) => void
}

/** Reads the preferences, and answers the window's reads and changes of them. */
export const holdPreferences = ({ profile, read, changed }: PreferencesOptions) => {
  let preferences: AppPreferences = DEFAULT_PREFERENCES
  const crashes = crashConsent(() => preferences.crashReports && !doNotTrack(process.env))
  const usage = crashConsent(() => preferences.usageData && !doNotTrack(process.env))
  let usageSince = 0

  const reading = readAppPreferences(profile()).then((kept) => {
    preferences = kept
    read(kept)
  })

  // Workspaces are still experimental: said once for the profile, claimed here so windows asking together never both say it.
  const claimHomesExperimental = claimOnce(
    async () => {
      await reading
      return preferences.homesExperimentalSaid
    },
    async () => {
      const kept = await writeAppPreference(profile(), 'homesExperimentalSaid', true)
      preferences = { ...preferences, homesExperimentalSaid: kept }
    },
  )
  answer('althar:claim-homes-experimental', () => claimHomesExperimental())
  // The app's own preferences, as kept; and a change to one, kept, then acted on at once. Anything a key can't hold fails, and the window says so.
  answer('althar:preferences', async () => {
    await reading
    return preferences
  })
  answer('althar:set-preference', async (_event, key, value) => {
    if (!isPreferenceKey(key)) throw new Error(`Althar has no preference ${String(key)}.`)
    if (OWN_CONTROL.includes(key)) throw new Error(`Althar changes ${key} only from its own control.`)
    // Pause reporting before any asynchronous work, including the preference's disk write.
    const changingUsage = key === 'usageData' && typeof value === 'boolean'
    const finish = changingUsage ? usage.changing() : key === 'crashReports' && typeof value === 'boolean' ? crashes.changing() : undefined
    try {
      await reading
      // Merged into the preferences as they stand once it is kept, so changes made together each stay.
      const kept = await writeAppPreference(profile(), key, value)
      preferences = { ...preferences, [key]: kept }
    } finally {
      if (changingUsage) usageSince = Date.now()
      finish?.()
    }
    changed(key, preferences)
    return preferences
  })

  return {
    /** The preferences as they stand. */
    now: () => preferences,
    /** Settles once they are read: a change waits for it. */
    read: reading,
    /** Changes some here, as a choice kept elsewhere already is, or is being. */
    hold: (some: Partial<AppPreferences>) => {
      preferences = { ...preferences, ...some }
    },
    /** Whether usage data may go now, and which choice it went by. */
    usage,
    /** When the person last changed usage data's switch: nothing that happened before then goes. */
    usageSince: () => usageSince,
    /** Whether crash reports may go now, and which choice they went by. */
    crashes,
  }
}

export type HeldPreferences = ReturnType<typeof holdPreferences>
