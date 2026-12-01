import { useCallback } from 'react'

import { useServices } from '../../data/services'
import { useSetting } from './useSetting'

/*
 * Whether a review of the person's team's pull request posts itself as soon
 * as its lead drafts it, as Settings shows and changes it: off unless they
 * turn it on, and never for a pull request from outside the team. A change
 * shows at once; if the runtime can't keep it, and it is still the latest,
 * the view reads again what the runtime kept, and says so.
 */

export interface PostTeamReviewsModel {
  readonly on: boolean
  /** The last change couldn't be kept. */
  readonly failed: boolean
  readonly set: (on: boolean) => void
}

/** Null until the settings are read. */
export const usePostTeamReviews = (): PostTeamReviewsModel | null => {
  const { client } = useServices()
  const { settings, failed, change } = useSetting()
  const set = useCallback(
    (on: boolean) =>
      change(
        (was) => ({ ...was, postTeamReviews: on }),
        () => client.setPostTeamReviews({ on }),
      ),
    [change, client],
  )

  return settings === undefined ? null : { on: settings.postTeamReviews, failed, set }
}
