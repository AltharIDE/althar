import { useCallback } from 'react'

import { canCall } from '../../../data/client'
import { useServices } from '../../../data/Services'
import { useSetting } from '../setting/useSetting'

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
  /** Absent in a window on another computer's workspace, which keeps it: reviews posting themselves are the person's word. */
  readonly set?: (on: boolean) => void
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

  // Letting reviews post themselves is the person's own word: a workspace on another computer keeps it from its window, which
  // reads it but shows no switch.
  return settings === undefined ? null : { on: settings.postTeamReviews, failed, ...(canCall(client, 'SetPostTeamReviews') ? { set } : {}) }
}
