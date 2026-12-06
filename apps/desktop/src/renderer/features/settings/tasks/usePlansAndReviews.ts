import { useCallback } from 'react'

import type { PlansAndReviews, PlansAndReviewsChange } from '@althar/contracts'

import { useServices } from '../../../data/Services'
import { useSetting } from '../setting/useSetting'

/*
 * How long work goes on alone, as Settings shows and changes it: the plan's
 * countdown, the rounds of review, when a quiet turn restarts and when agents
 * check in. A change shows at once and holds from the next plan, round or
 * look at a running turn; if it can't be kept, and it is still the latest,
 * the view reads again what the runtime kept, and says so.
 */

export interface PlansAndReviewsModel {
  readonly value: PlansAndReviews
  /** The last change couldn't be kept. */
  readonly failed: boolean
  readonly set: (change: PlansAndReviewsChange) => void
}

/** Null until the settings are read. */
export const usePlansAndReviews = (): PlansAndReviewsModel | null => {
  const { client } = useServices()
  const { settings, failed, change } = useSetting()
  const set = useCallback(
    (asked: PlansAndReviewsChange) =>
      change(
        (was) => ({ ...was, plansAndReviews: { ...was.plansAndReviews, ...definedOf(asked) } }),
        () => client.setPlansAndReviews(asked),
      ),
    [change, client],
  )

  return settings === undefined ? null : { value: settings.plansAndReviews, failed, set }
}

/** A change without what it leaves as it is. */
const definedOf = <T extends object>(change: T) =>
  Object.fromEntries(Object.entries(change).filter(([, value]) => value !== undefined)) as T
