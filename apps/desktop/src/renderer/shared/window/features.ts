import { useMemo, useSyncExternalStore } from 'react'

import { ALL_OFF, type FeatureFlag, type FeatureFlags, flagsIn } from '../../../main/preferences/featureFlags'
import { type Host, useServices } from '../../data/Services'

/*
 * The feature flags, as main handed them to this window and as one changes in any window (main/preferences/featureFlags.ts):
 * work on main that isn't released yet, each off until it is. A packaged app's are all off, always. What a flag hides
 * reads it here and draws nothing, and asks the runtime nothing, while it's off.
 */

const never = () => () => {}

/**
 * Every flag, as it stands: all off where the window was handed none. What the preload hands over is copied each time it
 * is read, so the window holds it by what it says, never by the object.
 */
export const useFeatures = (): FeatureFlags => useFeaturesOf(useServices().host)

/** As `useFeatures`, from a host given, where what draws them has no services around it, as the workspaces' dialogs. */
export const useFeaturesOf = (host: Pick<Host, 'features'>): FeatureFlags => {
  const said = useSyncExternalStore(host.features?.onChange ?? never, () => JSON.stringify(host.features?.now() ?? ALL_OFF))
  return useMemo(() => flagsIn(JSON.parse(said)), [said])
}

/** Whether one flag is on. */
export const useFeature = (flag: FeatureFlag): boolean => useFeatures()[flag]
