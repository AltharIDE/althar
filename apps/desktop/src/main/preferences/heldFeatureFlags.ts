import { readFileSync } from 'node:fs'
import { join } from 'node:path'

import { answer, answerNow } from '../ipc/ipc'
import {
  ALL_OFF,
  FEATURE_FLAGS_KEY,
  type FeatureFlag,
  type FeatureFlags,
  type FeaturesHanded,
  flagsIn,
  isFeatureFlag,
} from './featureFlags'
import { writePreference } from './preferences'

/*
 * The feature flags (featureFlags.ts) as this launch holds them. A packaged app holds them all off, reads nothing and
 * answers no change: there is no way to turn one on. A build from source reads them as the main process starts (a
 * few bytes of desktop.json, before the runtime or a window needs them, so the first frame shows only what is on), and
 * the Feature flags menu changes one: kept, then acted on at once, in the runtime and in every window. Each page reads
 * them as it loads (`althar:features-now`), so a page loaded again after a change never starts from an older one.
 */

export interface FeatureFlagsOptions {
  /** A build from source: only then can a flag be on. */
  readonly dev: boolean
  readonly profile: () => string
  /** Acts on a change, once it is kept. */
  readonly changed: (flags: FeatureFlags) => void
}

/** What desktop.json keeps of them, read at once: nothing where it can't be read. */
const keptIn = (profile: string): unknown => {
  try {
    const read: unknown = JSON.parse(readFileSync(join(profile, 'desktop.json'), 'utf8'))
    return typeof read === 'object' && read !== null ? (read as Record<string, unknown>)[FEATURE_FLAGS_KEY] : undefined
  } catch {
    return undefined
  }
}

export const holdFeatureFlags = ({ dev, profile, changed }: FeatureFlagsOptions) => {
  let flags: FeatureFlags = dev ? flagsIn(keptIn(profile())) : ALL_OFF

  // Each page reads them as it loads, whatever build this is: a packaged app's are all off, with no way to change them.
  answerNow('althar:features-now', (): FeaturesHanded => ({ flags, dev }))
  if (dev)
    answer('althar:set-feature-flag', async (_event, flag, on) => {
      if (!isFeatureFlag(flag) || typeof on !== 'boolean') throw new Error(`Althar has no feature flag ${String(flag)}.`)
      // Merged into the flags as they stand once it is kept, so changes made together each stay.
      const next = { ...flags, [flag]: on } satisfies FeatureFlags
      await writePreference(profile(), FEATURE_FLAGS_KEY, next)
      flags = { ...flags, [flag]: on }
      changed(flags)
      return flags
    })

  return {
    /** The flags as they stand: all off in a packaged app. */
    now: (): FeatureFlags => flags,
    /** Whether one is on. */
    on: (flag: FeatureFlag): boolean => flags[flag],
  }
}
