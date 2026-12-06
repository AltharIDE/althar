/*
 * Althar's feature flags: work already on main that isn't released yet, each off until it is. They are this
 * computer's alone, with nothing remote. A packaged app has them all off, always: it reads nothing and offers no way to
 * turn one on. A build from source (development) keeps them in the profile's desktop.json, under `featureFlags`, so
 * they last across restarts, and its window opens a small Feature flags menu by a shortcut (FeatureFlagsMenu.tsx).
 *
 * - `accounts`: the person's Althar account, in Althar Cloud: the door before the welcome, Your account in Settings,
 *   the line when a sign-in ended, and the runtime's sign-in and calls to the cloud. Off until the release after next.
 */

export const FEATURE_FLAGS = ['accounts'] as const
export type FeatureFlag = (typeof FEATURE_FLAGS)[number]
export type FeatureFlags = Readonly<Record<FeatureFlag, boolean>>

/** Every flag off: a packaged app's, always, and a build from source's until the person turns one on. */
export const ALL_OFF: FeatureFlags = { accounts: false }

/** Where desktop.json keeps them. */
export const FEATURE_FLAGS_KEY = 'featureFlags'

export const isFeatureFlag = (value: unknown): value is FeatureFlag => FEATURE_FLAGS.includes(value as FeatureFlag)

/** The flags as kept: each one on only where it is kept as `true`; anything else, or nothing, is off. */
export const flagsIn = (kept: unknown): FeatureFlags => {
  const object = typeof kept === 'object' && kept !== null && !Array.isArray(kept) ? (kept as Record<string, unknown>) : {}
  return Object.fromEntries(FEATURE_FLAGS.map((flag) => [flag, object[flag] === true])) as Record<FeatureFlag, boolean>
}

/** What main hands a window as it opens: the flags, and whether it is a build from source, which may change them. */
export interface FeaturesHanded {
  readonly flags: FeatureFlags
  readonly dev: boolean
}

/** The argument main hands each window with them, so its first frame shows only what is on. */
export const FEATURES_ARG = '--althar-features='

export const featuresArg = (handed: FeaturesHanded) => `${FEATURES_ARG}${JSON.stringify(handed)}`

/** What a window was handed in `FEATURES_ARG`, checked: all off, and no way to change them, where it is missing or isn't one. */
export const featuresFromArgs = (argv: readonly string[]): FeaturesHanded => {
  const arg = argv.find((one) => one.startsWith(FEATURES_ARG))
  if (arg === undefined) return { flags: ALL_OFF, dev: false }
  try {
    const value: unknown = JSON.parse(arg.slice(FEATURES_ARG.length))
    if (typeof value !== 'object' || value === null) return { flags: ALL_OFF, dev: false }
    const { flags, dev } = value as { flags?: unknown; dev?: unknown }
    return { flags: flagsIn(flags), dev: dev === true }
  } catch {
    return { flags: ALL_OFF, dev: false }
  }
}
