import { useSyncExternalStore } from 'react'

import { Said } from '@althar/ui/chrome'

import { heard, saidNow } from './useCopyTaskLink'

/** What a copy of a task's link said, over the window, while it does (`useCopyTaskLink`). */
export function LinkCopied() {
  const said = useSyncExternalStore(heard, saidNow)
  if (said === null) return null
  return said === 'copied' ? <Said>Link copied</Said> : <Said failed>Couldn’t copy the link</Said>
}
