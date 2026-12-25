import { useSyncExternalStore } from 'react'

import { Said } from '@althar/ui/chrome'
import { words } from '@althar/words'

import { heard, saidNow } from './useCopyTaskLink'

/** What a copy of a task's link said, over the window, while it does (`useCopyTaskLink`). */
export function LinkCopied() {
  const said = useSyncExternalStore(heard, saidNow)
  if (said === null) return null
  return said === 'copied' ? <Said>{words.app.shared.taskLink.copied}</Said> : <Said failed>{words.app.shared.taskLink.failed}</Said>
}
