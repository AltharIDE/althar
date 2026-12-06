import type { CloudAccount } from '@althar/contracts'
import { Problem } from '@althar/ui/primitives'
import { DeletionBanner } from '@althar/ui/screens'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'

import { messageOf } from '../../../data/client'
import { usePress } from '../../../data/press'
import { keys, reads } from '../../../data/reads'
import { useServices } from '../../../data/Services'
import { dayOf } from '../../../shared/account/useCloudAccount'

/**
 * Across the top of Settings while the person's Althar account waits to be deleted: when, and Cancel deletion, which
 * takes it away at once and puts it back, with its line, where the cloud didn't take it.
 */
export function AccountDeletionBanner() {
  const { client } = useServices()
  const cache = useQueryClient()
  const press = usePress()
  const account = useQuery(reads(client).cloudAccount()).data
  const [said, setSaid] = useState<string>()
  const deletion = account?.person?.deletion
  if (deletion === undefined) return null
  const cancel = () =>
    void press({
      show: () => {
        setSaid(undefined)
        cache.setQueryData<CloudAccount>(keys.cloudAccount, (was) => {
          if (was?.person == null) return was
          const { deletion: _deletion, ...person } = was.person
          return { ...was, person }
        })
      },
      send: () => client.cancelCloudDeletion({}),
      back: (failure) => {
        cache.setQueryData<CloudAccount>(keys.cloudAccount, (was) =>
          was?.person == null ? was : { ...was, person: { ...was.person, deletion } },
        )
        void cache.invalidateQueries({ queryKey: keys.cloudAccount, exact: true })
        setSaid(messageOf(failure))
      },
    })
  return (
    <>
      <DeletionBanner on={dayOf(deletion.dueAt)} onCancel={cancel} />
      {said !== undefined && (
        <Problem banner as="div">
          {said}
        </Problem>
      )}
    </>
  )
}
