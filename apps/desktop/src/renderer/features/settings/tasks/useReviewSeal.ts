import { useCallback } from 'react'

import type { SealStyle } from '@althar/contracts'

import { useServices } from '../../../data/Services'
import { useSetting } from '../setting/useSetting'

/*
 * Whether a pull request Althar opens says how its change was reviewed, and
 * how its seal looks, as Settings shows and changes them. A change shows at
 * once; if the runtime can't keep it, and it is still the latest, the view
 * reads again what the runtime kept, and says so.
 */

export interface ReviewSealModel {
  readonly on: boolean
  readonly style: SealStyle
  /** The last change couldn't be kept. */
  readonly failed: boolean
  readonly set: (on: boolean) => void
  readonly choose: (style: SealStyle) => void
}

/** Null until the settings are read. */
export const useReviewSeal = (): ReviewSealModel | null => {
  const { client } = useServices()
  // Its look and whether it shows are one setting: of changes to either, only the latest failing reads again.
  const { settings, failed, change } = useSetting()
  const set = useCallback(
    (on: boolean) =>
      change(
        (was) => ({ ...was, reviewSeal: { ...was.reviewSeal, on } }),
        () => client.setReviewSeal({ on }),
      ),
    [change, client],
  )
  const choose = useCallback(
    (style: SealStyle) =>
      change(
        (was) => ({ ...was, reviewSeal: { ...was.reviewSeal, style } }),
        () => client.setReviewSealStyle({ style }),
      ),
    [change, client],
  )

  return settings === undefined ? null : { ...settings.reviewSeal, failed, set, choose }
}
